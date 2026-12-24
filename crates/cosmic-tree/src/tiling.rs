//! One workspace's tiling: the tree, what is focused in it, and in which order
//! things were. Section numbers point into `docs/cosmic-tiling-rules.md`.

use crate::{
    geometry::{Axis, Direction, Frame, Rect},
    tree::{Group, GroupId, Key, Layout, Node, Path, Stack, StackId, StackRest},
};

/// What the keyboard acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Focus<W> {
    /// A window. If it is a tab, it is the active one.
    Window(W),
    /// A stack as a whole (Super+U on a tab).
    Stack(StackId),
    /// A group (Super+U again). `trail` is the way back in, outermost last.
    Group { id: GroupId, trail: Vec<Key<W>> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    /// Handled inside this tree.
    Handled,
    /// The way out of this tree: another workspace or output takes over.
    Edge,
}

/// Resizing pushes the chosen edge out, or pulls it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grow {
    Outwards,
    Inwards,
}

/// A piece of a tree on its way to another one, with what was focused in it.
#[derive(Debug, Clone)]
pub struct Detached<W> {
    pub(crate) node: Node<W>,
    pub(crate) focus: Focus<W>,
}

impl<W: Copy + Eq> Detached<W> {
    pub fn window(w: W) -> Self {
        Self {
            node: Node::Window(w),
            focus: Focus::Window(w),
        }
    }

    pub fn windows(&self) -> Vec<W> {
        self.node.windows()
    }

    pub fn key(&self) -> Key<W> {
        self.node.key()
    }

    pub fn node(&self) -> &Node<W> {
        &self.node
    }

    /// The window that shows: the only one, or a stack's active tab.
    pub fn front(&self) -> Option<W> {
        match &self.node {
            Node::Window(w) => Some(*w),
            Node::Stack(s) => Some(s.active()),
            Node::Group(_) => None,
        }
    }
}

/// How something enters a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arrival {
    /// Splits whatever tiled window was focused last.
    Fresh,
    /// Moved in from a neighbour in this direction: goes beside everything
    /// already there, on the side it came from.
    Moving(Direction),
}

/// A split being dragged by the pointer.
#[derive(Debug, Clone)]
pub struct SplitDrag {
    group: GroupId,
    axis: Axis,
    /// The child before the split.
    index: usize,
    start: Vec<i32>,
}

impl SplitDrag {
    pub fn axis(&self) -> Axis {
        self.axis
    }
}

/// The source of a swap (Super+X held), see [`Tiling::commit_swap`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap<W>(Focus<W>);

impl<W: PartialEq> Swap<W> {
    pub fn is_source(&self, focus: &Focus<W>) -> bool {
        self.0 == *focus
    }
}

fn min_length(axis: Axis) -> i32 {
    match axis {
        Axis::Row => 360,
        Axis::Column => 240,
    }
}

#[derive(Debug, Clone)]
pub struct Tiling<W> {
    pub(crate) root: Option<Node<W>>,
    pub(crate) focus: Option<Focus<W>>,
    /// Most recent first. Only windows that are in the tree.
    history: Vec<W>,
    press: u64,
}

impl<W> Default for Tiling<W> {
    fn default() -> Self {
        Self {
            root: None,
            focus: None,
            history: Vec::new(),
            press: 0,
        }
    }
}

impl<W: Copy + Eq> Tiling<W> {
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn from_parts(root: Option<Node<W>>, focus: Option<Focus<W>>, history: Vec<W>) -> Self {
        Self {
            root,
            focus,
            history,
            press: 0,
        }
    }

    pub fn root(&self) -> Option<&Node<W>> {
        self.root.as_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    pub fn focus(&self) -> Option<&Focus<W>> {
        self.focus.as_ref()
    }

    /// The one window that should get key presses. None while a group or a
    /// whole stack is selected.
    pub fn focused_window(&self) -> Option<W> {
        match self.focus {
            Some(Focus::Window(w)) => Some(w),
            _ => None,
        }
    }

    /// Everything Move, Stack and friends would act on.
    pub fn selected_windows(&self) -> Vec<W> {
        match (&self.focus, &self.root) {
            (Some(Focus::Window(w)), _) => vec![*w],
            (Some(focus), Some(root)) => self
                .path_of(focus)
                .map(|p| root.at(&p).windows())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn windows(&self) -> Vec<W> {
        self.root.as_ref().map(Node::windows).unwrap_or_default()
    }

    pub fn contains(&self, w: W) -> bool {
        self.root.as_ref().is_some_and(|r| r.leaf_of(w).is_some())
    }

    pub fn stack_of(&self, w: W) -> Option<&Stack<W>> {
        let root = self.root.as_ref()?;
        match root.at(&root.leaf_of(w)?) {
            Node::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn stack(&self, id: StackId) -> Option<&Stack<W>> {
        let root = self.root.as_ref()?;
        match root.at(&root.find(Key::Stack(id))?) {
            Node::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn layout(&self, frame: &Frame) -> Layout<W> {
        match &self.root {
            Some(root) => root.layout(frame.area, frame.gaps),
            None => Layout::empty(),
        }
    }

    /// Call when a modifier goes down or up. Within one press, walking off the
    /// end of a stack's tabs puts back the tab that was active when it began.
    pub fn modifiers_changed(&mut self) {
        self.press += 1;
    }

    fn path_of(&self, focus: &Focus<W>) -> Option<Path> {
        let root = self.root.as_ref()?;
        match focus {
            Focus::Window(w) => root.leaf_of(*w),
            Focus::Stack(id) => root.find(Key::Stack(*id)),
            Focus::Group { id, .. } => root.find(Key::Group(*id)),
        }
    }

    pub(crate) fn note_focus(&mut self, w: W) {
        self.history.retain(|h| *h != w);
        self.history.insert(0, w);
    }

    /// Focuses a window, bringing its tab to the front. Ends any selection.
    pub fn focus_window(&mut self, w: W) {
        let Some(root) = &mut self.root else { return };
        let Some(path) = root.leaf_of(w) else { return };
        if let Node::Stack(s) = root.at_mut(&path)
            && let Some(i) = s.position(w)
        {
            s.activate(i);
        }
        self.focus = Some(Focus::Window(w));
        self.note_focus(w);
    }

    /// Focus whatever was focused last, if what is focused now is gone.
    fn repair_focus(&mut self) {
        let Some(root) = &self.root else {
            self.focus = None;
            return;
        };
        match &self.focus {
            None => return,
            Some(focus) if self.path_of(focus).is_some() => return,
            Some(_) => {}
        }
        let last = self.history.iter().find_map(|h| root.leaf_of(*h));
        match root.at(&last.unwrap_or_default()) {
            Node::Window(w) => self.focus_window(*w),
            Node::Stack(s) => self.focus_window(s.active()),
            // Nothing in here was ever focused. Take the first window.
            node => {
                if let Some(w) = node.windows().first() {
                    self.focus_window(*w);
                }
            }
        }
    }

    // §1

    /// A new window. It joins the stack that was focused last if `join_stack`,
    /// and otherwise splits the tiled window that was.
    pub fn map(&mut self, w: W, join_stack: bool, frame: &Frame) {
        if join_stack
            && let Some(last) = self.history.first()
            && let Some(root) = &mut self.root
            && let Some(path) = root.leaf_of(*last)
            && let Node::Stack(s) = root.at_mut(&path)
        {
            s.remembered = None;
            s.push(w);
            self.focus_window(w);
            return;
        }
        self.attach(Detached::window(w), Arrival::Fresh, frame);
    }

    /// Puts a window or a whole subtree into this tree and focuses it.
    pub fn attach(&mut self, piece: Detached<W>, arrival: Arrival, frame: &Frame) {
        let Detached { node, focus } = piece;
        for w in node.windows().into_iter().rev() {
            self.note_focus(w);
        }
        self.root = Some(match (self.root.take(), arrival) {
            (None, _) => node,
            (Some(root), Arrival::Moving(dir)) => root.beside(node, dir.opposite()),
            (Some(root), Arrival::Fresh) => {
                let target = self
                    .history
                    .iter()
                    .find_map(|h| root.leaf_of(*h))
                    .and_then(|path| {
                        let rect = root
                            .layout(frame.area, frame.gaps)
                            .get(root.at(&path).key())?;
                        Some((path, Axis::along_longer(rect.size())))
                    });
                let (path, axis) =
                    target.unwrap_or_else(|| (Vec::new(), Axis::along_longer(frame.output)));
                root.rewrite(&path, |old| Node::Group(Group::pair(axis, old, node)))
            }
        });
        if let Focus::Window(w) = focus {
            self.note_focus(w);
        }
        self.focus = Some(focus);
    }

    // §2

    /// Takes a window out: it closed, or it is leaving for somewhere else.
    pub fn remove(&mut self, w: W) {
        self.history.retain(|h| *h != w);
        let Some(root) = self.root.take() else { return };
        let Some(path) = root.leaf_of(w) else {
            self.root = Some(root);
            return;
        };
        // COSMIC keeps the active tab's index, so closing any tab of the
        // focused stack can bring another one to the front.
        let was_focused = match self.focus {
            Some(Focus::Window(f)) => root.leaf_of(f).as_ref() == Some(&path),
            _ => false,
        };
        let mut next_tab = None;
        let mut emptied = false;
        let root = root.rewrite(&path, |leaf| match leaf {
            Node::Stack(s) => {
                let index = s.position(w).unwrap_or_default();
                let keep = s.clone();
                match s.remove(index) {
                    StackRest::Stack(s) => {
                        next_tab = Some(s.active());
                        Node::Stack(s)
                    }
                    StackRest::Gone => {
                        emptied = true;
                        Node::Stack(keep)
                    }
                }
            }
            other => {
                emptied = true;
                other
            }
        });
        self.root = if emptied {
            root.extract(&path).1
        } else {
            Some(root)
        };
        if was_focused && let Some(tab) = next_tab {
            self.focus_window(tab);
        }
        self.repair_focus();
    }

    /// Takes out what is focused, to put it somewhere else with
    /// [`Tiling::attach`]. A focused tab takes its whole stack along.
    pub fn detach_focused(&mut self) -> Option<Detached<W>> {
        let focus = self.focus.clone()?;
        let path = self.path_of(&focus)?;
        self.detach_at(&path, focus)
    }

    pub(crate) fn detach_at(&mut self, path: &[usize], focus: Focus<W>) -> Option<Detached<W>> {
        let (node, rest) = self.root.take()?.extract(path);
        self.root = rest;
        let gone = node.windows();
        self.history.retain(|h| !gone.contains(h));
        self.repair_focus();
        Some(Detached { node, focus })
    }

    pub(crate) fn detach_leaf_of(&mut self, w: W) -> Option<Detached<W>> {
        let path = self.root.as_ref()?.leaf_of(w)?;
        self.detach_at(&path, Focus::Window(w))
    }

    // §3

    /// Super+Shift+arrow. Purely about the tree; sizes on screen don't matter.
    pub fn move_focused(&mut self, dir: Direction) -> Outcome {
        let Some(focus) = self.focus.clone() else {
            return Outcome::Edge;
        };
        let Some(path) = self.path_of(&focus) else {
            return Outcome::Edge;
        };
        if let Focus::Window(w) = focus
            && self.move_in_stack(w, &path, dir)
        {
            return Outcome::Handled;
        }
        let Some(root) = self.root.take() else {
            return Outcome::Edge;
        };
        let (root, outcome) = move_node(root, &path, dir);
        self.root = Some(root);
        outcome
    }

    /// S1 and S2: along the tabs, then out of the stack.
    fn move_in_stack(&mut self, w: W, path: &[usize], dir: Direction) -> bool {
        let Some(Node::Stack(s)) = self.root.as_mut().map(|r| r.at_mut(path)) else {
            return false;
        };
        let len = s.tabs().len();
        if len == 1 {
            return false;
        }
        let active = s.active_index();
        match dir {
            Direction::Left if active > 0 => s.swap_active_with(active - 1),
            Direction::Right if active + 1 < len => s.swap_active_with(active + 1),
            _ => {
                self.root = self.root.take().map(|root| {
                    root.rewrite(path, |leaf| {
                        let Node::Stack(s) = leaf else { return leaf };
                        match s.remove(active) {
                            StackRest::Stack(mut s) => {
                                if let Some(r) = s.remembered {
                                    s.activate(r.index);
                                }
                                Node::Stack(s).beside(Node::Window(w), dir)
                            }
                            StackRest::Gone => Node::Window(w),
                        }
                    })
                });
            }
        }
        true
    }

    // §4

    /// Super+arrow. A walk over the tree; rectangles only pick between the
    /// children of a group that runs across the direction.
    pub fn focus_direction(&mut self, dir: Direction, frame: &Frame) -> Outcome {
        let Some(focus) = self.focus.clone() else {
            return Outcome::Edge;
        };
        let Some(path) = self.path_of(&focus) else {
            return Outcome::Edge;
        };
        let press = self.press;
        if let Focus::Window(_) = focus
            && let Some(Node::Stack(s)) = self.root.as_mut().map(|r| r.at_mut(&path))
        {
            let before = s.remember(press);
            let active = s.active_index();
            let next = match dir {
                Direction::Left => active.checked_sub(1),
                Direction::Right => Some(active + 1).filter(|i| *i < s.tabs().len()),
                Direction::Up | Direction::Down => None,
            };
            s.activate(next.unwrap_or(before));
            let tab = s.active();
            self.focus_window(tab);
            if next.is_some() {
                return Outcome::Handled;
            }
        }
        self.walk_from(&path, dir, frame)
    }

    fn walk_from(&mut self, path: &[usize], dir: Direction, frame: &Frame) -> Outcome {
        let Some(root) = &self.root else {
            return Outcome::Edge;
        };
        let layout = root.layout(frame.area, frame.gaps);
        match walk(root, path, dir, &layout) {
            Some(w) => {
                self.focus_window(w);
                Outcome::Handled
            }
            None => Outcome::Edge,
        }
    }

    // §5

    /// Super+O: flips the group the focused node is in.
    pub fn toggle_orientation(&mut self) {
        let Some(path) = self.focus.as_ref().and_then(|f| self.path_of(f)) else {
            return;
        };
        if let Some((_, parent)) = path.split_last()
            && let Some(g) = self.root.as_mut().and_then(|r| r.group_at_mut(parent))
        {
            g.flip();
        }
    }

    // §6

    /// One step of keyboard resizing: moves the focused node's `edge` by `px`.
    pub fn resize(&mut self, edge: Direction, grow: Grow, px: i32, frame: &Frame) {
        let Some(path) = self.focus.as_ref().and_then(|f| self.path_of(f)) else {
            return;
        };
        let Some((parent, index, other)) = self.edge_with_neighbour(&path, |axis| {
            (axis == edge.axis()).then_some(edge).into_iter().collect()
        }) else {
            return;
        };
        let min = min_length(edge.axis());
        let Some(mut sizes) = self.lengths_at(&parent, frame) else {
            return;
        };
        let (shrinks, grows) = match grow {
            Grow::Outwards => (other, index),
            Grow::Inwards => (index, other),
        };
        if sizes[shrinks] + sizes[grows] < 2 * min {
            return;
        }
        let shrunk = (sizes[shrinks] - px).max(min);
        sizes[grows] += sizes[shrinks] - shrunk;
        sizes[shrinks] = shrunk;
        self.set_lengths_at(&parent, &sizes);
    }

    /// Starts dragging the split at one of `edges` of the leaf `w` is in.
    pub fn start_split_drag(&self, w: W, edges: &[Direction], frame: &Frame) -> Option<SplitDrag> {
        let path = self.root.as_ref()?.leaf_of(w)?;
        let (parent, index, other) = self.edge_with_neighbour(&path, |axis| {
            [
                Direction::Left,
                Direction::Right,
                Direction::Up,
                Direction::Down,
            ]
            .into_iter()
            .filter(|d| d.axis() == axis && edges.contains(d))
            .collect()
        })?;
        let group = self.root.as_ref()?.group_at(&parent)?;
        Some(SplitDrag {
            group: group.id(),
            axis: group.axis(),
            index: index.min(other),
            start: self.lengths_at(&parent, frame)?,
        })
    }

    /// `delta` is the pointer's total travel along the split's axis.
    pub fn drag_split(&mut self, drag: &SplitDrag, delta: i32) {
        let Some(root) = &mut self.root else { return };
        let Some(path) = root.find(Key::Group(drag.group)) else {
            return;
        };
        let Some(group) = root.group_at_mut(&path) else {
            return;
        };
        if group.len() != drag.start.len() || group.axis() != drag.axis {
            return;
        }
        let min = min_length(drag.axis);
        let mut sizes = drag.start.clone();
        let pair = sizes[drag.index] + sizes[drag.index + 1];
        if pair < 2 * min {
            return;
        }
        sizes[drag.index] = (sizes[drag.index] + delta).clamp(min, pair - min);
        sizes[drag.index + 1] = pair - sizes[drag.index];
        group.set_lengths(&sizes);
    }

    /// Climbs until a group has something across one of the wanted edges.
    /// Gives that group, the child we came from, and the one across.
    fn edge_with_neighbour(
        &self,
        path: &[usize],
        wanted: impl Fn(Axis) -> Vec<Direction>,
    ) -> Option<(Path, usize, usize)> {
        let root = self.root.as_ref()?;
        let mut path = path;
        while let Some((index, parent)) = path.split_last() {
            let group = root.group_at(parent)?;
            for dir in wanted(group.axis()) {
                if let Some(other) = group.neighbour(*index, dir) {
                    return Some((parent.to_vec(), *index, other));
                }
            }
            path = parent;
        }
        None
    }

    fn lengths_at(&self, path: &[usize], frame: &Frame) -> Option<Vec<i32>> {
        let root = self.root.as_ref()?;
        let group = root.group_at(path)?;
        let rect = self.layout(frame).get(Key::Group(group.id()))?;
        Some(group.lengths(rect.length(group.axis())))
    }

    fn set_lengths_at(&mut self, path: &[usize], lengths: &[i32]) {
        if let Some(g) = self.root.as_mut().and_then(|r| r.group_at_mut(path)) {
            g.set_lengths(lengths);
        }
    }

    // §7

    /// Super+U: select one level more.
    pub fn select_out(&mut self) {
        let Some(root) = &self.root else { return };
        let Some(focus) = &self.focus else { return };
        let Some(path) = self.path_of(focus) else {
            return;
        };
        if let (Focus::Window(_), Node::Stack(s)) = (focus, root.at(&path)) {
            self.focus = Some(Focus::Stack(s.id()));
            return;
        }
        let Some((_, parent)) = path.split_last() else {
            return;
        };
        let Some(group) = root.group_at(parent) else {
            return;
        };
        let mut trail = match focus {
            Focus::Group { trail, .. } => trail.clone(),
            _ => Vec::new(),
        };
        trail.push(root.at(&path).key());
        self.focus = Some(Focus::Group {
            id: group.id(),
            trail,
        });
    }

    /// Super+I: back in, the way we came.
    pub fn select_in(&mut self) {
        match self.focus.clone() {
            Some(Focus::Stack(id)) => {
                if let Some(tab) = self.stack(id).map(Stack::active) {
                    self.focus_window(tab);
                }
            }
            Some(Focus::Group { id, mut trail }) => {
                let Some(root) = &self.root else { return };
                let Some(group) = root.find(Key::Group(id)).and_then(|p| root.group_at(&p)) else {
                    return;
                };
                let came_from = trail.pop();
                let child = group
                    .nodes()
                    .iter()
                    .find(|n| Some(n.key()) == came_from)
                    .unwrap_or(&group.nodes()[0]);
                match child {
                    Node::Window(w) => {
                        let w = *w;
                        self.focus_window(w);
                    }
                    Node::Stack(s) => self.focus = Some(Focus::Stack(s.id())),
                    Node::Group(g) => {
                        self.focus = Some(Focus::Group { id: g.id(), trail });
                    }
                }
            }
            Some(Focus::Window(_)) | None => {}
        }
    }

    // §8

    /// Super+S: window to stack, stack to windows, selection to one stack.
    pub fn toggle_stack(&mut self, frame: &Frame) {
        let Some(focus) = self.focus.clone() else {
            return;
        };
        let Some(path) = self.path_of(&focus) else {
            return;
        };
        let layout = self.layout(frame);
        let mut new_focus = focus;
        self.root = self.root.take().map(|root| {
            root.rewrite(&path, |node| match node {
                Node::Window(w) => Node::Stack(Stack::new(w, [])),
                Node::Group(g) => {
                    let windows = Node::Group(g).windows();
                    new_focus = Focus::Window(windows[0]);
                    Node::Stack(Stack::new(windows[0], windows[1..].iter().copied()))
                }
                Node::Stack(s) => {
                    let first_split = layout
                        .get(Key::Stack(s.id()))
                        .map_or(Axis::Column, |r| Axis::along_longer(r.size()));
                    let (node, focus) = unstack(&s, first_split);
                    new_focus = focus;
                    node
                }
            })
        });
        match new_focus {
            Focus::Window(w) => self.focus_window(w),
            other => self.focus = Some(other),
        }
    }

    // §11

    /// Super+X going down: remembers what is focused as the thing to swap.
    pub fn start_swap(&self) -> Option<Swap<W>> {
        self.focus.clone().map(Swap)
    }

    /// Super+arrow while Super+X is held. The source is never a target, so
    /// this goes past the other tabs of the stack it is in.
    pub fn focus_for_swap(&mut self, swap: &Swap<W>, dir: Direction, frame: &Frame) -> Outcome {
        if self.focus.as_ref() != Some(&swap.0) {
            return self.focus_direction(dir, frame);
        }
        match self.path_of(&swap.0) {
            Some(path) => self.walk_from(&path, dir, frame),
            None => Outcome::Edge,
        }
    }

    /// Super+X let go: swaps the source with what is focused by then. Slots
    /// keep their sizes, and a tab swaps on its own. Focus stays on the source.
    pub fn commit_swap(&mut self, swap: Swap<W>) {
        let source = swap.0;
        let Some(target) = self.focus.clone() else {
            return;
        };
        let (Some(a), Some(b)) = (self.path_of(&source), self.path_of(&target)) else {
            return;
        };
        let Some(root) = &mut self.root else { return };
        let tab = |focus: &Focus<W>, path: &[usize], root: &Node<W>| match (focus, root.at(path)) {
            (Focus::Window(w), Node::Stack(s)) => s.position(*w),
            _ => None,
        };
        let (tab_a, tab_b) = (tab(&source, &a, root), tab(&target, &b, root));

        if a.starts_with(&b) || b.starts_with(&a) {
            // The same place, or one holds the other. Nothing to swap.
        } else {
            let taken = |focus: &Focus<W>, path: &[usize], tab: Option<usize>| match (focus, tab) {
                (Focus::Window(w), Some(_)) => Node::Window(*w),
                _ => root.at(path).clone(),
            };
            let node_a = taken(&source, &a, tab_a);
            let node_b = taken(&target, &b, tab_b);
            for (path, tab, incoming) in [(&a, tab_a, node_b), (&b, tab_b, node_a)] {
                match (tab, root.at_mut(path)) {
                    (Some(i), Node::Stack(s)) => s.replace(i, &incoming.windows()),
                    (_, slot) => *slot = incoming,
                }
            }
        }
        match source {
            Focus::Window(w) => self.focus_window(w),
            other => self.focus = Some(other),
        }
        self.repair_focus();
    }
}

/// Members nest one into the next. COSMIC doesn't lay out in between, so only
/// the first split sees a real shape and every later one is a column.
fn unstack<W: Copy + Eq>(s: &Stack<W>, first_split: Axis) -> (Node<W>, Focus<W>) {
    let [first, middle @ .., last] = s.tabs() else {
        let only = s.active();
        return (Node::Window(only), Focus::Window(only));
    };
    let rest = middle.iter().rev().fold(Node::Window(*last), |below, w| {
        Node::Group(Group::pair(Axis::Column, Node::Window(*w), below))
    });
    let group = Group::pair(first_split, Node::Window(*first), rest);
    let focus = Focus::Group {
        id: group.id(),
        trail: vec![Key::Window(s.active())],
    };
    (Node::Group(group), focus)
}

/// §3 from M0 on. `path` is the node to move.
fn move_node<W: Copy + Eq>(root: Node<W>, path: &[usize], dir: Direction) -> (Node<W>, Outcome) {
    let Some((&index, parent)) = path.split_last() else {
        return (root, Outcome::Edge); // M0
    };
    let Some(group) = root.group_at(parent) else {
        return (root, Outcome::Edge);
    };

    // M1: across the group's axis, so go beside the whole group.
    if group.axis() != dir.axis() {
        let root = root.rewrite(parent, |g| go_beside(g, &[index], dir));
        return (root, Outcome::Handled);
    }

    if let Some(neighbour) = group.neighbour(index, dir) {
        let root = root.rewrite(parent, |g| match g {
            Node::Group(g) => move_within(g, index, neighbour, dir),
            leaf => leaf,
        });
        return (root, Outcome::Handled);
    }

    // M7: at the group's end. One level up always settles it.
    let Some((&child, grandparent)) = parent.split_last() else {
        return (root, Outcome::Edge); // M8
    };
    let root = root.rewrite(grandparent, |g| match g {
        Node::Group(outer) if outer.axis() == dir.axis() => {
            // M2: in next to the group we came out of.
            let (node, rest) = Node::Group(outer).extract(&[child, index]);
            match rest {
                Some(Node::Group(mut outer)) => {
                    let at = if dir.is_forward() { child + 1 } else { child };
                    outer.insert_split(child, at, node);
                    Node::Group(outer)
                }
                _ => unreachable!("taking a grandchild out leaves the group"),
            }
        }
        g => go_beside(g, &[child, index], dir), // M1, one level up
    });
    (root, Outcome::Handled)
}

fn go_beside<W: Copy + Eq>(group: Node<W>, inner: &[usize], dir: Direction) -> Node<W> {
    let (node, rest) = group.extract(inner);
    match rest {
        Some(rest) => rest.beside(node, dir),
        None => node,
    }
}

/// M3 to M6: there is a neighbour in the group we are already in.
fn move_within<W: Copy + Eq>(
    mut group: Group<W>,
    index: usize,
    neighbour: usize,
    dir: Direction,
) -> Node<W> {
    if group.len() > 2 {
        // M6: share the neighbour's slot, on the side we came from.
        let (node, rest) = group.remove(index);
        let slot = if neighbour > index {
            neighbour - 1
        } else {
            neighbour
        };
        return rest.rewrite(&[slot], |n| n.beside(node, dir.opposite()));
    }

    let joins = matches!(
        (&group.nodes()[index], &group.nodes()[neighbour]),
        (Node::Window(_), Node::Stack(_)) | (_, Node::Group(_))
    );
    if !joins {
        group.swap_with_sizes(index, neighbour); // M5
        return Node::Group(group);
    }

    let (node, rest) = group.remove(index);
    match (node, rest) {
        // M3
        (Node::Window(w), Node::Stack(mut s)) => {
            let at = match dir {
                Direction::Right => 0,
                _ => s.tabs().len(),
            };
            s.remembered = None;
            s.insert(at, w);
            Node::Stack(s)
        }
        (node, Node::Group(mut g)) => {
            let len = g.len();
            if g.axis() == dir.axis() {
                g.insert(if dir.is_forward() { 0 } else { len }, node); // M4a, M4b
                Node::Group(g)
            } else if len % 2 == 0 {
                g.insert(len / 2, node); // M4c
                Node::Group(g)
            } else {
                // M4d
                Node::Group(g).rewrite(&[len / 2], |middle| middle.beside(node, dir.opposite()))
            }
        }
        (_, rest) => rest,
    }
}

fn walk<W: Copy + Eq>(
    root: &Node<W>,
    from: &[usize],
    dir: Direction,
    layout: &Layout<W>,
) -> Option<W> {
    let origin = exit_point(layout.get(root.at(from).key())?, dir);
    let mut path = from;
    let (mut into, main) = loop {
        let (index, parent) = path.split_last()?;
        let group = root.group_at(parent)?;
        if group.axis() == dir.axis()
            && let Some(i) = group.neighbour(*index, dir)
        {
            break (&group.nodes()[i], group.axis());
        }
        path = parent;
    };
    loop {
        into = match into {
            Node::Window(w) => return Some(*w),
            Node::Stack(s) => return Some(s.active()),
            Node::Group(g) if g.axis() == main => {
                let i = if dir.is_forward() { 0 } else { g.len() - 1 };
                &g.nodes()[i]
            }
            Node::Group(g) => g.nodes().iter().min_by(|a, b| {
                let distance = |n: &Node<W>| {
                    layout.get(n.key()).map_or(f64::MAX, |r| {
                        let (x, y) = entry_point(r, dir);
                        f64::from(x - origin.0).hypot(f64::from(y - origin.1))
                    })
                };
                distance(a).total_cmp(&distance(b))
            })?,
        };
    }
}

fn exit_point(r: Rect, dir: Direction) -> (i32, i32) {
    match dir {
        Direction::Right => (r.right(), r.y + r.h / 2 - 1),
        Direction::Left => (r.x, r.y + r.h / 2 - 1),
        Direction::Up => (r.x + r.w / 2 - 1, r.y),
        Direction::Down => (r.x + r.w / 2 - 1, r.bottom()),
    }
}

fn entry_point(r: Rect, dir: Direction) -> (i32, i32) {
    match dir {
        Direction::Right => (r.x, r.y + r.h / 2),
        Direction::Left => (r.right(), r.y + r.h / 2),
        Direction::Up => (r.x + r.w / 2, r.bottom()),
        // Not a typo here: COSMIC measures from the top-right corner going
        // down, not the top middle. Copied so focus lands where it does there.
        Direction::Down => (r.right(), r.y),
    }
}
