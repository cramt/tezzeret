//! Dragging a tiled window with the pointer (§10). While it lasts, windows are
//! laid out with a band inside every group's edges, so there is room to aim at
//! the group itself as well as at the windows in it.

use crate::{
    geometry::{Axis, Direction, Frame, Point, Rect, Sides},
    tiling::{Arrival, Detached, Focus, Tiling},
    tree::{Group, GroupId, Key, Layout, Node, Stack},
};

const BAND: i32 = 32;
/// A band that is already the target is easier to stay in.
const BAND_HELD: i32 = 80;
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

impl<W> Zone<W> {
    fn key(self) -> Key<W> {
        match self {
            Zone::Stack(k) | Zone::Split(k, _) => k,
            Zone::Edge(g, _) | Zone::Between(g, _) => Key::Group(g),
        }
    }
}

#[derive(Debug, Clone)]
enum Carried<W> {
    /// Still in the tree it came from: a drop now changes nothing.
    InSlot(Key<W>),
    /// Out of its tree, which has closed up behind it.
    Lifted {
        piece: Detached<W>,
        zone: Option<Zone<W>>,
    },
}

#[derive(Debug, Clone)]
pub struct Drag<W> {
    window: W,
    carried: Carried<W>,
    /// When the pointer left the zone in effect.
    left_at: Option<u64>,
}

/// What to show for a drag.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview<W> {
    /// Where the windows go meanwhile.
    pub layout: Layout<W>,
    /// The spot a drop would land on.
    pub hint: Option<Rect>,
}

impl<W: Copy + Eq> Drag<W> {
    /// Picks up the window or stack that `w` is in.
    pub fn start(tiling: &Tiling<W>, w: W) -> Option<Self> {
        let root = tiling.root()?;
        let key = root.at(&root.leaf_of(w)?).key();
        Some(Self {
            window: w,
            carried: Carried::InSlot(key),
            left_at: None,
        })
    }

    /// Pulls one tab out of its stack. The stack keeps the slot.
    pub fn start_tab(tiling: &mut Tiling<W>, w: W) -> Option<Self> {
        if tiling.stack_of(w)?.tabs().len() == 1 {
            return Self::start(tiling, w);
        }
        tiling.remove(w);
        Some(Self::carrying(w))
    }

    /// A window that wasn't tiled to begin with.
    pub fn carrying(w: W) -> Self {
        Self {
            window: w,
            carried: Carried::Lifted {
                piece: Detached::window(w),
                zone: None,
            },
            left_at: None,
        }
    }

    /// The window under the pointer when the drag began.
    pub fn window(&self) -> W {
        self.window
    }

    pub fn is_in_slot(&self) -> bool {
        matches!(self.carried, Carried::InSlot(_))
    }

    /// Windows that are in no tree while this drag lasts.
    pub fn lifted(&self) -> Option<&Detached<W>> {
        match &self.carried {
            Carried::InSlot(_) => None,
            Carried::Lifted { piece, .. } => Some(piece),
        }
    }

    pub fn zone(&self) -> Option<Zone<W>> {
        match self.carried {
            Carried::InSlot(_) => None,
            Carried::Lifted { zone, .. } => zone,
        }
    }

    /// The pointer went to another tree. `home` closes up, and nothing is
    /// targeted yet.
    pub fn leave(&mut self, home: &mut Tiling<W>) {
        self.left_at = None;
        match &mut self.carried {
            Carried::Lifted { zone, .. } => *zone = None,
            Carried::InSlot(_) => {
                if let Some(piece) = home.detach_leaf_of(self.window) {
                    self.carried = Carried::Lifted { piece, zone: None };
                }
            }
        }
    }

    /// The pointer moved over `tiling`. While [`Drag::is_in_slot`], that has to
    /// be the tree the drag started in. `now` is any clock in milliseconds.
    pub fn motion(&mut self, tiling: &mut Tiling<W>, area: Rect, pointer: Point, now: u64) {
        let current = self.zone();
        let shown = self.shown(tiling);
        let hovered = match shown.root() {
            Some(root) => zone_at(root, area, pointer, current),
            None => None,
        };
        let stays = match hovered {
            // Outside everything: nothing changes.
            None => true,
            // Over itself, or over a group that only the preview has.
            Some(z) if z.key() == self.own_key() => true,
            Some(z) if !has(tiling, z.key()) => true,
            Some(z) => Some(z) == current,
        };
        if stays {
            self.left_at = None;
            return;
        }
        let settle = if self.is_in_slot() {
            SETTLE_LEAVING_SLOT_MS
        } else {
            SETTLE_MS
        };
        if now.saturating_sub(*self.left_at.get_or_insert(now)) < settle {
            return;
        }
        if self.is_in_slot() {
            self.leave(tiling);
        }
        self.left_at = None;
        if let Carried::Lifted { zone, .. } = &mut self.carried {
            // Lifting may have collapsed the group that was aimed at.
            *zone = hovered.filter(|z| has(tiling, z.key()));
        }
    }

    fn own_key(&self) -> Key<W> {
        match &self.carried {
            Carried::InSlot(key) => *key,
            Carried::Lifted { piece, .. } => piece.key(),
        }
    }

    /// The tree as the drag shows it: only a split makes room beforehand.
    fn shown(&self, tiling: &Tiling<W>) -> Tiling<W> {
        let mut shown = tiling.clone();
        if let Carried::Lifted {
            piece,
            zone: Some(zone @ Zone::Split(..)),
        } = &self.carried
        {
            drop_at(&mut shown, piece.clone(), *zone);
        }
        shown
    }

    pub fn preview(&self, tiling: &Tiling<W>, area: Rect) -> Preview<W> {
        let shown = self.shown(tiling);
        let layout = shown
            .root()
            .map_or_else(Layout::empty, |r| group_view(r, area));
        let hint = match self.zone() {
            _ if self.is_in_slot() => layout.get(self.own_key()),
            None if tiling.is_empty() => Some(area),
            None => None,
            Some(Zone::Split(..)) => layout.get(self.own_key()),
            Some(Zone::Stack(key)) => layout.get(key),
            Some(Zone::Edge(id, dir)) => layout
                .get(Key::Group(id))
                .map(|r| band(r, dir, BAND).inset(BAND / 4)),
            Some(Zone::Between(id, i)) => between(&shown, &layout, id, i),
        };
        Preview { layout, hint }
    }

    /// Lets go over `tiling`, which must be the tree last passed to
    /// [`Drag::motion`]. The dragged window ends up focused.
    pub fn finish(self, tiling: &mut Tiling<W>, frame: &Frame) {
        match self.carried {
            Carried::InSlot(_) => {}
            Carried::Lifted { piece, zone } => match zone {
                Some(zone) if has(tiling, zone.key()) => drop_at(tiling, piece, zone),
                _ => tiling.attach(piece, Arrival::Fresh, frame),
            },
        }
        tiling.focus_window(self.window);
    }
}

fn has<W: Copy + Eq>(tiling: &Tiling<W>, key: Key<W>) -> bool {
    tiling.root().is_some_and(|r| r.find(key).is_some())
}

fn drop_at<W: Copy + Eq>(tiling: &mut Tiling<W>, piece: Detached<W>, zone: Zone<W>) {
    let Some(root) = tiling.root.take() else {
        return;
    };
    let Some(path) = root.find(zone.key()) else {
        tiling.root = Some(root);
        return;
    };
    let Detached { node, focus } = piece;
    for w in node.windows() {
        tiling.note_focus(w);
    }
    tiling.root = Some(root.rewrite(&path, |target| match (zone, target) {
        (Zone::Stack(_), target) => {
            let mut stack = match target {
                Node::Stack(s) => s,
                Node::Window(w) => Stack::new(w, []),
                group @ Node::Group(_) => return group,
            };
            stack.remembered = None;
            for w in node.windows() {
                stack.push(w);
            }
            Node::Stack(stack)
        }
        (Zone::Split(_, dir), target) => target.beside(node, dir),
        (Zone::Edge(_, dir), Node::Group(mut g)) if g.axis() == dir.axis() => {
            let at = if dir.is_forward() { g.len() } else { 0 };
            g.insert(at, node);
            Node::Group(g)
        }
        (Zone::Edge(_, dir), target) => target.beside(node, dir),
        (Zone::Between(_, i), Node::Group(mut g)) => {
            let at = (i + 1).min(g.len());
            g.insert(at, node);
            Node::Group(g)
        }
        (Zone::Between(..), target) => target,
    }));
    match focus {
        Focus::Window(w) => tiling.focus_window(w),
        other => tiling.focus = Some(other),
    }
}

/// The layout while dragging.
pub(crate) fn group_view<W: Copy + Eq>(root: &Node<W>, area: Rect) -> Layout<W> {
    fn place<W: Copy + Eq>(node: &Node<W>, rect: Rect, out: &mut Layout<W>) {
        out.push(node.key(), rect);
        if let Node::Group(g) = node {
            for (child, rect) in g.nodes().iter().zip(children(g, rect)) {
                place(child, rect, out);
            }
        }
    }
    let mut out = Layout::empty();
    place(root, area, &mut out);
    out
}

fn children<W: Copy + Eq>(g: &Group<W>, rect: Rect) -> Vec<Rect> {
    let last = g.len() - 1;
    g.split(rect.inset(BAND))
        .into_iter()
        .enumerate()
        .map(|(i, r)| {
            let before = if i > 0 { BAND / 2 } else { 0 };
            let after = if i < last { BAND / 2 } else { 0 };
            r.trim(match g.axis() {
                Axis::Row => Sides {
                    left: before,
                    right: after,
                    ..Sides::default()
                },
                Axis::Column => Sides {
                    up: before,
                    down: after,
                    ..Sides::default()
                },
            })
        })
        .collect()
}

fn band(r: Rect, dir: Direction, thick: i32) -> Rect {
    match dir {
        Direction::Left => Rect::new(r.x, r.y, thick, r.h),
        Direction::Right => Rect::new(r.right() - thick, r.y, thick, r.h),
        Direction::Up => Rect::new(r.x, r.y, r.w, thick),
        Direction::Down => Rect::new(r.x, r.bottom() - thick, r.w, thick),
    }
}

fn between<W: Copy + Eq>(
    tiling: &Tiling<W>,
    layout: &Layout<W>,
    id: GroupId,
    index: usize,
) -> Option<Rect> {
    let root = tiling.root()?;
    let group = root.group_at(&root.find(Key::Group(id))?)?;
    let before = layout.get(group.nodes().get(index)?.key())?;
    let after = layout.get(group.nodes().get(index + 1)?.key())?;
    Some(
        match group.axis() {
            Axis::Row => Rect::new(before.right(), before.y, after.x - before.right(), before.h),
            Axis::Column => Rect::new(
                before.x,
                before.bottom(),
                before.w,
                after.y - before.bottom(),
            ),
        }
        .inset(BAND / 4),
    )
}

fn zone_at<W: Copy + Eq>(
    root: &Node<W>,
    area: Rect,
    p: Point,
    current: Option<Zone<W>>,
) -> Option<Zone<W>> {
    if !area.contains(p) {
        return None;
    }
    let (mut node, mut rect) = (root, area);
    while let Node::Group(g) = node {
        let rects = children(g, rect);
        match rects.iter().position(|r| r.contains(p)) {
            Some(i) => (node, rect) = (&g.nodes()[i], rects[i]),
            None => return Some(zone_in_group(g, rect, &rects, p, current)),
        }
    }
    Some(zone_in_leaf(node.key(), rect, p))
}

fn zone_in_group<W: Copy + Eq>(
    g: &Group<W>,
    mut rect: Rect,
    children: &[Rect],
    p: Point,
    current: Option<Zone<W>>,
) -> Zone<W> {
    for dir in Direction::ALL {
        let edge = Zone::Edge(g.id(), dir);
        let thick = if current == Some(edge) {
            BAND_HELD
        } else {
            BAND
        };
        if band(rect, dir, thick).contains(p) {
            return edge;
        }
        let mut strip = Sides::default();
        strip.set(dir, thick);
        rect = rect.trim(strip);
    }
    let started = children
        .iter()
        .filter(|r| match g.axis() {
            Axis::Row => r.x <= p.x,
            Axis::Column => r.y <= p.y,
        })
        .count();
    Zone::Between(g.id(), started.saturating_sub(1))
}

fn zone_in_leaf<W: Copy + Eq>(key: Key<W>, r: Rect, p: Point) -> Zone<W> {
    let (dx, dy) = (p.x - r.x, p.y - r.y);
    let third = |n: i32| (f64::from(n) / 3.0).round() as i32;
    let middle = |d: i32, n: i32| (third(n)..2 * third(n)).contains(&d);
    if middle(dx, r.w) && middle(dy, r.h) {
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
