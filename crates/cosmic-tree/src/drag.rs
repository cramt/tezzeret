//! Dragging a tiled window with the pointer (§10). While it lasts, windows are
//! laid out with a band inside every group's edges, so there is room to aim at
//! the group itself as well as at the windows in it.

use crate::geometry::{Axis, Direction, Frame, Point, Rect, Sides};
use crate::tiling::{Arrival, Detached, Focus, Tiling};
use crate::tree::{Group, GroupId, Key, Layout, Node};

/// The band inside a group's edges, and the gap between its children.
const BAND: i32 = 32;
/// The band the pointer is already in is thicker, so it takes more to leave.
const BAND_IN_EFFECT: i32 = 80;
const SETTLE_MS: u64 = 150;
const SETTLE_LEAVING_SLOT_MS: u64 = 500;

/// Where a drop would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone<W> {
    /// The middle of a window or stack: join it.
    Stack(Key<W>),
    /// Near one side of a window or stack: split it.
    Split(Key<W>, Direction),
    /// The band inside a group's edge.
    Edge(GroupId, Direction),
    /// Between children `.1` and `.1 + 1` of a group.
    Between(GroupId, usize),
}

impl<W: Copy> Zone<W> {
    fn node(&self) -> Key<W> {
        match self {
            Zone::Stack(key) | Zone::Split(key, _) => *key,
            Zone::Edge(id, _) | Zone::Between(id, _) => Key::Group(*id),
        }
    }
}

/// What is being dragged is either still in the tree or in no tree at all.
#[derive(Debug, Clone)]
enum Held<W> {
    InSlot(Key<W>),
    /// With the zone in effect. None is "nothing targeted yet".
    Lifted(Detached<W>, Option<Zone<W>>),
}

#[derive(Debug, Clone)]
pub struct Drag<W> {
    window: W,
    held: Held<W>,
    /// When the pointer left the zone in effect, or the own slot.
    left_at: Option<u64>,
    /// The group a split makes in the preview. The same one every time, so
    /// that it can be told from the real ones.
    preview_group: GroupId,
}

/// What to show for a drag.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview<W> {
    /// Where the windows go meanwhile.
    pub layout: Layout<W>,
    /// The spot a drop would land on.
    pub hint: Option<Rect>,
}

/// What the pointer is over.
enum Hit<W> {
    /// Nothing at all.
    Outside,
    /// Where the window goes already: its slot, or what the preview made up.
    Current,
    Zone(Zone<W>),
}

impl<W: Copy + Eq> Drag<W> {
    fn new(window: W, held: Held<W>) -> Self {
        Self {
            window,
            held,
            left_at: None,
            preview_group: GroupId::fresh(),
        }
    }

    /// Picks up the window or stack that `w` is in.
    pub fn start(tiling: &Tiling<W>, w: W) -> Option<Self> {
        let leaf = tiling.leaf(w)?;
        Some(Self::new(w, Held::InSlot(leaf.key())))
    }

    /// Pulls one tab out of its stack. The stack keeps the slot.
    pub fn start_tab(tiling: &mut Tiling<W>, w: W) -> Option<Self> {
        // The only tab is the whole stack, and that has a slot to go back to.
        if tiling.stack_of(w).is_none_or(|s| s.tabs().len() == 1) {
            return Self::start(tiling, w);
        }
        tiling.remove(w);
        Some(Self::carrying(w))
    }

    /// A window that wasn't tiled to begin with.
    pub fn carrying(w: W) -> Self {
        Self::new(w, Held::Lifted(Detached::window(w), None))
    }

    /// The window under the pointer when the drag began.
    pub fn window(&self) -> W {
        self.window
    }

    pub fn is_in_slot(&self) -> bool {
        matches!(self.held, Held::InSlot(_))
    }

    /// Windows that are in no tree while this drag lasts.
    pub fn lifted(&self) -> Option<&Detached<W>> {
        match &self.held {
            Held::InSlot(_) => None,
            Held::Lifted(piece, _) => Some(piece),
        }
    }

    pub fn zone(&self) -> Option<Zone<W>> {
        match self.held {
            Held::InSlot(_) => None,
            Held::Lifted(_, zone) => zone,
        }
    }

    /// The pointer went to another tree. `home` closes up, and nothing is
    /// targeted yet.
    pub fn leave(&mut self, home: &mut Tiling<W>) {
        self.target(home, None);
    }

    /// Puts a zone into effect. Leaving the own slot closes it.
    fn target(&mut self, tiling: &mut Tiling<W>, new: Option<Zone<W>>) {
        self.left_at = None;
        match &mut self.held {
            Held::Lifted(_, zone) => *zone = new,
            Held::InSlot(_) => {
                if let Some(piece) = tiling.detach(Focus::Window(self.window)) {
                    self.held = Held::Lifted(piece, new);
                }
            }
        }
    }

    /// The pointer moved over `tiling`. While [`Drag::is_in_slot`], that has to
    /// be the tree the drag started in. `now` is any clock in milliseconds.
    pub fn motion(&mut self, tiling: &mut Tiling<W>, area: Rect, pointer: Point, now: u64) {
        let hit = self.hit(tiling, area, pointer);
        let zone = match hit {
            Hit::Outside => return,
            Hit::Current => {
                self.left_at = None;
                return;
            }
            Hit::Zone(zone) if self.zone() == Some(zone) => {
                self.left_at = None;
                return;
            }
            Hit::Zone(zone) => zone,
        };
        let delay = if self.is_in_slot() {
            SETTLE_LEAVING_SLOT_MS
        } else {
            SETTLE_MS
        };
        if now.saturating_sub(*self.left_at.get_or_insert(now)) < delay {
            return;
        }
        let zone = match self.held {
            Held::InSlot(slot) => without_slot(zone, slot, tiling),
            Held::Lifted(..) => zone,
        };
        self.target(tiling, Some(zone));
        // The zone's group can have gone with the slot. Then what matters is
        // what the pointer is over now.
        if tiling.node(zone.node()).is_none() {
            let instead = match self.hit(tiling, area, pointer) {
                Hit::Zone(zone) => Some(zone),
                Hit::Outside | Hit::Current => None,
            };
            self.target(tiling, instead);
        }
    }

    /// The zone in effect, if its node is still there.
    fn valid_zone(&self, tiling: &Tiling<W>) -> Option<Zone<W>> {
        self.zone()
            .filter(|zone| tiling.node(zone.node()).is_some())
    }

    /// The tree as shown: with a placeholder where a split makes room for one,
    /// and in a tree that has no other place for it.
    fn shown(&self, tiling: &Tiling<W>) -> Option<Node<W>> {
        let placeholder = Node::Window(self.window);
        let Some(root) = tiling.root().cloned() else {
            return self.lifted().map(|_| placeholder);
        };
        if let Some(Zone::Split(key, dir)) = self.valid_zone(tiling)
            && let Some(path) = root.find(key)
        {
            let id = self.preview_group;
            return Some(root.edit(&path, |old| old.split_as(id, placeholder, dir)));
        }
        Some(root)
    }

    /// Whether a node of the shown tree is where the window goes already.
    fn is_current(&self, key: Key<W>) -> bool {
        let slot = match self.held {
            Held::InSlot(slot) => slot,
            Held::Lifted(..) => Key::Window(self.window),
        };
        key == slot || key == Key::Group(self.preview_group)
    }

    fn hit(&self, tiling: &Tiling<W>, area: Rect, pointer: Point) -> Hit<W> {
        let shown = self.shown(tiling);
        let Some(mut node) = shown.as_ref() else {
            return Hit::Outside;
        };
        if !area.contains(pointer) {
            return Hit::Outside;
        }
        let mut rect = area;
        while let Node::Group(group) = node {
            let views = child_views(group, rect);
            match views.iter().position(|view| view.contains(pointer)) {
                Some(i) => (node, rect) = (&group.nodes()[i], views[i]),
                None if self.is_current(node.key()) => return Hit::Current,
                None => return self.hit_group(group, rect, &views, pointer),
            }
        }
        if self.is_current(node.key()) {
            return Hit::Current;
        }
        Hit::Zone(leaf_zone(node.key(), rect, pointer))
    }

    /// Z-2: in the band of a group, or between its children.
    fn hit_group(&self, group: &Group<W>, rect: Rect, views: &[Rect], p: Point) -> Hit<W> {
        let id = group.id();
        // This order decides whose the corners are.
        for dir in Direction::ALL {
            let edge = Zone::Edge(id, dir);
            let band = if self.zone() == Some(edge) {
                BAND_IN_EFFECT
            } else {
                BAND
            };
            let depth = match dir {
                Direction::Left => p.x - rect.x,
                Direction::Up => p.y - rect.y,
                Direction::Right => rect.right() - 1 - p.x,
                Direction::Down => rect.bottom() - 1 - p.y,
            };
            if depth < band {
                return Hit::Zone(edge);
            }
        }
        let starts_before = |view: &&Rect| match group.axis() {
            Axis::Row => view.x <= p.x,
            Axis::Column => view.y <= p.y,
        };
        let before = views
            .iter()
            .filter(starts_before)
            .count()
            .saturating_sub(1)
            .min(group.len() - 2);
        // Dropping next to the own slot is dropping in it.
        if let Held::InSlot(slot) = self.held
            && group.nodes()[before..=before + 1]
                .iter()
                .any(|n| n.key() == slot)
        {
            return Hit::Current;
        }
        Hit::Zone(Zone::Between(id, before))
    }

    pub fn preview(&self, tiling: &Tiling<W>, area: Rect) -> Preview<W> {
        let mut layout = Layout::new();
        if let Some(shown) = self.shown(tiling) {
            group_view(&shown, area, &mut layout);
        }
        let hint = match (&self.held, self.valid_zone(tiling)) {
            (Held::InSlot(slot), _) => layout.get(*slot),
            (Held::Lifted(..), None) => layout.get(Key::Window(self.window)),
            (_, Some(Zone::Stack(key))) => layout.get(key),
            (_, Some(Zone::Split(..))) => layout.get(Key::Window(self.window)),
            (_, Some(Zone::Edge(id, dir))) => {
                layout.get(Key::Group(id)).map(|rect| band_at(rect, dir))
            }
            (_, Some(Zone::Between(id, i))) => match tiling.node(Key::Group(id)) {
                Some(Node::Group(group)) => gap_after(group, i, &layout),
                _ => None,
            },
        };
        Preview { layout, hint }
    }

    /// Lets go over `tiling`, which must be the tree last passed to
    /// [`Drag::motion`]. The dragged window ends up focused.
    pub fn finish(self, tiling: &mut Tiling<W>, frame: &Frame) {
        let zone = self.valid_zone(tiling);
        let piece = match self.held {
            Held::InSlot(_) => {
                tiling.focus_window(self.window);
                return;
            }
            Held::Lifted(piece, _) => piece,
        };
        match zone {
            None => tiling.attach(piece, Arrival::Fresh, frame),
            Some(Zone::Stack(key)) => tiling.stack_onto(key, &piece),
            Some(Zone::Split(key, dir)) => tiling.split_node(key, dir, piece),
            Some(Zone::Between(id, i)) => tiling.insert_into(id, i + 1, piece),
            Some(Zone::Edge(id, dir)) => match tiling.node(Key::Group(id)) {
                Some(Node::Group(group)) if group.axis() == dir.axis() => {
                    let at = if dir.is_forward() { group.len() } else { 0 };
                    tiling.insert_into(id, at, piece);
                }
                _ => tiling.split_node(Key::Group(id), dir, piece),
            },
        }
    }
}

/// A gap is named by the child before it, and there is one child less once
/// the slot closes.
fn without_slot<W: Copy + Eq>(zone: Zone<W>, slot: Key<W>, tiling: &Tiling<W>) -> Zone<W> {
    if let Zone::Between(id, i) = zone
        && let Some(Node::Group(group)) = tiling.node(Key::Group(id))
        && group.nodes()[..i].iter().any(|n| n.key() == slot)
    {
        return Zone::Between(id, i - 1);
    }
    zone
}

/// Z-3: the middle ninth joins, and otherwise it is the nearest side, by
/// fraction of the size rather than by distance.
fn leaf_zone<W>(key: Key<W>, r: Rect, p: Point) -> Zone<W> {
    let third = |len: i32| (f64::from(len) / 3.0).round() as i32;
    let (w3, h3) = (third(r.w), third(r.h));
    let (dx, dy) = (p.x - r.x, p.y - r.y);
    if (w3..2 * w3).contains(&dx) && (h3..2 * h3).contains(&dy) {
        return Zone::Stack(key);
    }
    let (fx, fy) = (
        f64::from(dx) / f64::from(r.w),
        f64::from(dy) / f64::from(r.h),
    );
    let dir = if fx.min(1.0 - fx) < fy.min(1.0 - fy) {
        if fx < 0.5 {
            Direction::Left
        } else {
            Direction::Right
        }
    } else if fy < 0.5 {
        Direction::Up
    } else {
        Direction::Down
    };
    Zone::Split(key, dir)
}

/// Where a group's children go while dragging, given where the group does.
fn child_views<W: Copy + Eq>(group: &Group<W>, rect: Rect) -> Vec<Rect> {
    let last = group.len() - 1;
    let towards_start = match group.axis() {
        Axis::Row => Direction::Left,
        Axis::Column => Direction::Up,
    };
    group
        .slots(rect.inset(BAND))
        .into_iter()
        .enumerate()
        .map(|(i, slot)| {
            let mut sides = Sides::default();
            if i > 0 {
                sides.set(towards_start, BAND / 2);
            }
            if i < last {
                sides.set(towards_start.opposite(), BAND / 2);
            }
            slot.trim(sides)
        })
        .collect()
}

fn group_view<W: Copy + Eq>(node: &Node<W>, rect: Rect, out: &mut Layout<W>) {
    out.push(node.key(), rect);
    if let Node::Group(group) = node {
        for (child, view) in group.nodes().iter().zip(child_views(group, rect)) {
            group_view(child, view, out);
        }
    }
}

fn band_at(r: Rect, dir: Direction) -> Rect {
    match dir {
        Direction::Left => Rect::new(r.x, r.y, BAND, r.h),
        Direction::Right => Rect::new(r.right() - BAND, r.y, BAND, r.h),
        Direction::Up => Rect::new(r.x, r.y, r.w, BAND),
        Direction::Down => Rect::new(r.x, r.bottom() - BAND, r.w, BAND),
    }
}

fn gap_after<W: Copy + Eq>(group: &Group<W>, i: usize, layout: &Layout<W>) -> Option<Rect> {
    let a = layout.get(group.nodes().get(i)?.key())?;
    let b = layout.get(group.nodes().get(i + 1)?.key())?;
    Some(match group.axis() {
        Axis::Row => Rect::new(a.right(), a.y, b.x - a.right(), a.h),
        Axis::Column => Rect::new(a.x, a.bottom(), a.w, b.y - a.bottom()),
    })
}
