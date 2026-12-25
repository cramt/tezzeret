//! One workspace's tiling: the tree, what is focused in it, and in which order
//! things were. Section numbers point into `docs/cosmic-tiling-rules.md`.

use crate::geometry::{Axis, Direction, Frame, Point, Rect, Sides};
use crate::tree::{Group, GroupId, Key, Layout, Node, Path, Stack, StackId, beside};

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
    node: Node<W>,
    /// Something inside `node`, or `node` itself.
    focus: Focus<W>,
    /// The part of the old tree's history that is about this piece.
    history: Vec<W>,
}

impl<W: Copy + Eq> Detached<W> {
    pub fn window(w: W) -> Self {
        Self {
            node: Node::Window(w),
            focus: Focus::Window(w),
            history: vec![w],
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
        self.node.front()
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
    /// How many children the group had. With another number, `index` may be a
    /// different split by now.
    children: usize,
    /// The child before the split.
    index: usize,
    axis: Axis,
    /// Lengths on both sides when the drag began.
    start: (i32, i32),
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
        match (&self.0, focus) {
            // The way back in has no part in what is selected.
            (Focus::Group { id: a, .. }, Focus::Group { id: b, .. }) => a == b,
            (a, b) => a == b,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Tiling<W> {
    root: Option<Node<W>>,
    /// Always names something in the tree. Only an empty tree has none, or one
    /// that [`Tiling::from_parts`] was told to leave without.
    focus: Option<Focus<W>>,
    /// Focused windows, most recent first, all of them in the tree. COSMIC
    /// remembers stacks rather than tabs, so a tab here stands for its stack.
    history: Vec<W>,
}

impl<W> Default for Tiling<W> {
    fn default() -> Self {
        Self {
            root: None,
            focus: None,
            history: Vec::new(),
        }
    }
}

/// The least a tile can be resized to. A pair has to have room for two.
fn min_length(axis: Axis) -> i32 {
    match axis {
        Axis::Row => 360,
        Axis::Column => 240,
    }
}

/// Where new windows go when a node is split along `axis`.
fn after(axis: Axis) -> Direction {
    match axis {
        Axis::Row => Direction::Right,
        Axis::Column => Direction::Down,
    }
}

/// Half the inner gap on every side of a tile, adding up to exactly one gap
/// between two of them.
fn half_gaps(frame: &Frame) -> Sides {
    let before = frame.gaps.inner / 2;
    let after = frame.gaps.inner - before;
    Sides {
        left: before,
        right: after,
        up: before,
        down: after,
    }
}

/// What the root's children divide up. Tiles lose their half gaps from this.
fn root_slot(frame: &Frame) -> Rect {
    let half = half_gaps(frame);
    let edge = frame.gaps.outer + frame.gaps.inner;
    frame.area.trim(Sides {
        left: edge - half.left,
        right: edge - half.right,
        up: edge - half.up,
        down: edge - half.down,
    })
}

fn lay_out<W: Copy + Eq>(node: &Node<W>, slot: Rect, gaps: Sides, out: &mut Layout<W>) {
    out.push(node.key(), slot.trim(gaps));
    if let Node::Group(g) = node {
        for (child, slot) in g.nodes().iter().zip(g.slots(slot)) {
            lay_out(child, slot, gaps, out);
        }
    }
}

/// §4 rule 4: the point focus leaves a rect from. The 1 px off centre makes
/// ties go to the first candidate.
fn leaving(r: Rect, dir: Direction) -> Point {
    let (across_x, across_y) = (r.x + r.w / 2 - 1, r.y + r.h / 2 - 1);
    let (x, y) = match dir {
        Direction::Right => (r.right(), across_y),
        Direction::Left => (r.x, across_y),
        Direction::Up => (across_x, r.y),
        Direction::Down => (across_x, r.bottom()),
    };
    Point { x, y }
}

/// The point focus enters a rect at. Going down that is a corner and not the
/// middle of the edge; COSMIC does it that way (F7).
fn entering(r: Rect, dir: Direction) -> Point {
    let (x, y) = match dir {
        Direction::Right => (r.x, r.y + r.h / 2),
        Direction::Left => (r.right(), r.y + r.h / 2),
        Direction::Up => (r.x + r.w / 2, r.bottom()),
        Direction::Down => (r.right(), r.y),
    };
    Point { x, y }
}

fn distance_squared(a: Point, b: Point) -> i64 {
    let (dx, dy) = (i64::from(a.x - b.x), i64::from(a.y - b.y));
    dx * dx + dy * dy
}

/// Who gets focus on entering `node` coming from `from`. Goes no deeper than
/// `stop`.
fn descend<'a, W: Copy + Eq>(
    mut node: &'a Node<W>,
    from: Rect,
    dir: Direction,
    layout: &Layout<W>,
    stop: Option<Key<W>>,
) -> &'a Node<W> {
    while let Node::Group(g) = node
        && stop != Some(node.key())
    {
        let nodes = g.nodes();
        node = if g.axis() != dir.axis() {
            let start = leaving(from, dir);
            nodes
                .iter()
                .min_by_key(|n| {
                    let rect = layout.get(n.key()).unwrap_or_default();
                    distance_squared(start, entering(rect, dir))
                })
                .unwrap_or(&nodes[0])
        } else if dir.is_forward() {
            &nodes[0]
        } else {
            &nodes[nodes.len() - 1]
        };
    }
    node
}

impl<W: Copy + Eq> Tiling<W> {
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn from_parts(root: Option<Node<W>>, focus: Option<Focus<W>>, history: Vec<W>) -> Self {
        let mut tiling = Self {
            root,
            focus: None,
            history,
        };
        let here = tiling.windows();
        tiling.history.retain(|w| here.contains(w));
        match focus {
            Some(Focus::Window(w)) => tiling.focus_window(w),
            Some(focus) if tiling.path_of(&focus).is_some() => tiling.focus = Some(focus),
            _ => {}
        }
        tiling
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
                .map(|path| root.at(&path).windows())
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    pub fn windows(&self) -> Vec<W> {
        self.root.as_ref().map(Node::windows).unwrap_or_default()
    }

    pub fn contains(&self, w: W) -> bool {
        self.leaf(w).is_some()
    }

    pub fn stack_of(&self, w: W) -> Option<&Stack<W>> {
        match self.leaf(w)? {
            Node::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn stack(&self, id: StackId) -> Option<&Stack<W>> {
        match self.node(Key::Stack(id))? {
            Node::Stack(s) => Some(s),
            _ => None,
        }
    }

    pub fn layout(&self, frame: &Frame) -> Layout<W> {
        let mut out = Layout::new();
        if let Some(root) = &self.root {
            lay_out(root, root_slot(frame), half_gaps(frame), &mut out);
        }
        out
    }

    /// Call when a modifier goes down or up. Within one press, walking off the
    /// end of a stack's tabs puts back the tab that was active when it began.
    pub fn modifiers_changed(&mut self) {
        if let Some(root) = &mut self.root {
            root.stacks_mut(&mut Stack::note_tab);
        }
    }

    /// Focuses a window, bringing its tab to the front. Ends any selection.
    pub fn focus_window(&mut self, w: W) {
        let Some(root) = &mut self.root else { return };
        let Some(path) = root.find_leaf(w) else {
            return;
        };
        if let Node::Stack(s) = root.at_mut(&path) {
            s.activate(w);
        }
        self.history.retain(|h| *h != w);
        self.history.insert(0, w);
        self.focus = Some(Focus::Window(w));
    }

    // Finding and editing

    pub(crate) fn node(&self, key: Key<W>) -> Option<&Node<W>> {
        let root = self.root.as_ref()?;
        Some(root.at(&root.find(key)?))
    }

    /// The window's own node, or the stack it is a tab of.
    pub(crate) fn leaf(&self, w: W) -> Option<&Node<W>> {
        let root = self.root.as_ref()?;
        Some(root.at(&root.find_leaf(w)?))
    }

    /// The node a focus is on. For a tab, that is its stack.
    fn path_of(&self, focus: &Focus<W>) -> Option<Path> {
        let root = self.root.as_ref()?;
        match focus {
            Focus::Window(w) => root.find_leaf(*w),
            Focus::Stack(id) => root.find(Key::Stack(*id)),
            Focus::Group { id, .. } => root.find(Key::Group(*id)),
        }
    }

    fn focused_path(&self) -> Option<Path> {
        self.path_of(self.focus.as_ref()?)
    }

    /// The stack the focused window is a tab of.
    fn focused_tab_stack(&mut self) -> Option<&mut Stack<W>> {
        let path = self.root.as_ref()?.find_leaf(self.focused_window()?)?;
        match self.root.as_mut()?.at_mut(&path) {
            Node::Stack(s) => Some(s),
            _ => None,
        }
    }

    fn edit(&mut self, path: &[usize], f: impl FnOnce(Node<W>) -> Node<W>) {
        self.root = self.root.take().map(|root| root.edit(path, f));
    }

    /// Takes a node out without looking after focus or history.
    fn take(&mut self, path: &[usize]) -> Option<Node<W>> {
        let (rest, node) = self.root.take()?.take(path);
        self.root = rest;
        Some(node)
    }

    fn slot_at(&self, path: &[usize], frame: &Frame) -> Rect {
        let mut slot = root_slot(frame);
        if let Some(root) = &self.root {
            for (depth, i) in path.iter().enumerate() {
                slot = root.group_at(&path[..depth]).slots(slot)[*i];
            }
        }
        slot
    }

    /// Focuses a node as a whole. A window can only be focused itself.
    fn focus_node(&mut self, key: Key<W>, trail: Vec<Key<W>>) {
        match key {
            Key::Window(w) => self.focus_window(w),
            Key::Stack(id) => self.focus = Some(Focus::Stack(id)),
            Key::Group(id) => self.focus = Some(Focus::Group { id, trail }),
        }
    }

    /// A tab left its stack. The stack keeps its place in the history, under
    /// the name of the tab that is active now.
    fn hand_over_history(&mut self, gone: W, active: W) {
        if let Some(i) = self.history.iter().position(|h| *h == gone) {
            match self.history.iter().position(|h| *h == active) {
                Some(j) if j < i => {}
                _ => {
                    self.history.retain(|h| *h != active);
                    self.history.insert(i, active);
                }
            }
            self.history.retain(|h| *h != gone);
        }
    }

    /// After something left the tree: focus what took its place, or else what
    /// was focused before.
    fn repair_focus(&mut self) {
        let Some(root) = &self.root else {
            self.focus = None;
            self.history.clear();
            return;
        };
        let front_of = |w: W| root.find_leaf(w).and_then(|path| root.at(&path).front());
        let still_there = match &self.focus {
            Some(Focus::Window(w)) => match front_of(*w) {
                Some(front) if front == *w => true,
                Some(front) => {
                    self.focus_window(front);
                    return;
                }
                None => false,
            },
            Some(focus) => self.path_of(focus).is_some(),
            None => false,
        };
        if !still_there {
            let next = self.history.iter().find_map(|w| front_of(*w));
            let next = next.or_else(|| front_of(root.first()));
            if let Some(w) = next {
                self.focus_window(w);
            }
        }
    }

    // §1: placement

    /// A new window. It joins the stack that was focused last if `join_stack`,
    /// and otherwise splits the tiled window that was.
    pub fn map(&mut self, w: W, join_stack: bool, frame: &Frame) {
        if self.contains(w) {
            self.focus_window(w);
            return;
        }
        if join_stack
            && let Some(path) = self.target()
            && let Some(Node::Stack(s)) = self.root.as_mut().map(|root| root.at_mut(&path))
        {
            s.push(w);
            self.focus_window(w);
            return;
        }
        self.attach(Detached::window(w), Arrival::Fresh, frame);
    }

    /// Puts a window or a whole subtree into this tree and focuses it.
    pub fn attach(&mut self, piece: Detached<W>, arrival: Arrival, frame: &Frame) {
        let (path, side) = match (arrival, self.target()) {
            (Arrival::Moving(dir), _) => (Path::new(), dir.opposite()),
            (Arrival::Fresh, Some(path)) => {
                let size = self.slot_at(&path, frame).trim(half_gaps(frame)).size();
                (path, after(Axis::along_longer(size)))
            }
            (Arrival::Fresh, None) => (Path::new(), after(Axis::along_longer(frame.output))),
        };
        self.receive(piece, |tiling, node| {
            tiling.edit(&path, |old| old.split(node, side));
        });
    }

    /// The leaf that was focused last.
    fn target(&self) -> Option<Path> {
        self.root.as_ref()?.find_leaf(*self.history.first()?)
    }

    /// Lets `place` put a piece somewhere, unless the tree is empty and there
    /// is only one place. What was focused in the piece stays focused.
    pub(crate) fn receive(&mut self, piece: Detached<W>, place: impl FnOnce(&mut Self, Node<W>)) {
        let Detached {
            node,
            focus,
            mut history,
        } = piece;
        if self.root.is_none() {
            self.root = Some(node);
        } else {
            place(self, node);
        }
        history.append(&mut self.history);
        self.history = history;
        match focus {
            Focus::Window(w) => self.focus_window(w),
            focus => self.focus = Some(focus),
        }
    }

    // §10: what a drop does, once the zone is known

    pub(crate) fn split_node(&mut self, key: Key<W>, side: Direction, piece: Detached<W>) {
        self.receive(piece, |tiling, node| {
            if let Some(path) = tiling.root.as_ref().and_then(|root| root.find(key)) {
                tiling.edit(&path, |old| old.split(node, side));
            }
        });
    }

    pub(crate) fn insert_into(&mut self, id: GroupId, at: usize, piece: Detached<W>) {
        self.receive(piece, |tiling, node| {
            if let Some(root) = &mut tiling.root
                && let Some(path) = root.find(Key::Group(id))
            {
                let group = root.group_at_mut(&path);
                group.insert(at.min(group.len()), node);
            }
        });
    }

    /// Adds windows to a stack, making a window one first. The last one ends up
    /// active.
    pub(crate) fn stack_onto(&mut self, key: Key<W>, piece: &Detached<W>) {
        let Some(path) = self.root.as_ref().and_then(|root| root.find(key)) else {
            return;
        };
        let windows = piece.windows();
        self.edit(&path, |old| match old {
            Node::Window(w) => Node::Stack(Stack::of(w, windows.iter().copied())),
            Node::Stack(mut s) => {
                windows.iter().for_each(|w| s.push(*w));
                Node::Stack(s)
            }
            group => group,
        });
        if let Some(last) = windows.last() {
            self.focus_window(*last);
        }
    }

    // §2: removal

    /// Takes a window out: it closed, or it is leaving for somewhere else.
    pub fn remove(&mut self, w: W) {
        let Some(path) = self.root.as_ref().and_then(|root| root.find_leaf(w)) else {
            return;
        };
        if let Some(Node::Stack(s)) = self.root.as_mut().map(|root| root.at_mut(&path))
            && s.remove(w)
        {
            let active = s.active();
            self.hand_over_history(w, active);
            if self.focus == Some(Focus::Window(w)) {
                self.focus = Some(Focus::Window(active));
            }
        } else {
            self.take(&path);
            self.history.retain(|h| *h != w);
        }
        self.repair_focus();
    }

    /// Takes out what is focused, to put it somewhere else with
    /// [`Tiling::attach`]. A focused tab takes its whole stack along.
    pub fn detach_focused(&mut self) -> Option<Detached<W>> {
        let focus = self.focus.clone()?;
        self.detach(focus)
    }

    /// Takes out the node that `focus` is on, to have `focus` wherever it goes.
    pub(crate) fn detach(&mut self, focus: Focus<W>) -> Option<Detached<W>> {
        let path = self.path_of(&focus)?;
        let node = self.take(&path)?;
        let gone = node.windows();
        let (history, rest) = std::mem::take(&mut self.history)
            .into_iter()
            .partition(|w| gone.contains(w));
        self.history = rest;
        self.repair_focus();
        Some(Detached {
            node,
            focus,
            history,
        })
    }

    // §3: moving

    /// Super+Shift+arrow. Purely about the tree; sizes on screen don't matter.
    pub fn move_focused(&mut self, dir: Direction) -> Outcome {
        if self.move_tab(dir) {
            return Outcome::Handled;
        }
        let Some(path) = self.focused_path() else {
            return Outcome::Edge;
        };
        let Some((index, parent)) = path.split_last() else {
            return Outcome::Edge; // M0
        };
        let Some(root) = &self.root else {
            return Outcome::Edge;
        };
        let group = root.group_at(parent);
        if group.axis() != dir.axis() {
            self.move_out_of(&path, parent, dir); // M1
        } else if let Some(neighbour) = beside(*index, group.len(), dir) {
            self.move_towards(&path, neighbour, dir);
        } else if let Some((climbed, above)) = parent.split_last() {
            // The climb ends here whatever this group looks like.
            if root.group_at(above).axis() != dir.axis() {
                self.move_out_of(&path, above, dir); // M1
            } else if let Some(node) = self.take(&path)
                && let Some(root) = &mut self.root
            {
                root.group_at_mut(above).insert_climbed(*climbed, dir, node); // M2
            }
        } else {
            return Outcome::Edge; // M8
        }
        Outcome::Handled
    }

    /// S1 and S2. False if there is no tab to move on its own.
    fn move_tab(&mut self, dir: Direction) -> bool {
        let Some(stack) = self.focused_tab_stack() else {
            return false;
        };
        if let Some(to) = stack.towards(dir) {
            stack.reorder_active(to);
            return true;
        }
        let key = Key::Stack(stack.id());
        let Some(w) = stack.pull_active() else {
            return false;
        };
        let active = stack.active();
        self.hand_over_history(w, active);
        if let Some(path) = self.root.as_ref().and_then(|root| root.find(key)) {
            self.edit(&path, |stack| stack.split(Node::Window(w), dir));
        }
        self.focus_window(w);
        true
    }

    /// Takes the node at `path` out and puts it beside its ancestor.
    fn move_out_of(&mut self, path: &[usize], ancestor: &[usize], dir: Direction) {
        if let Some(node) = self.take(path) {
            self.edit(ancestor, |rest| rest.split(node, dir));
        }
    }

    /// M3 to M6: the node at `path` has a neighbour that way in its own group.
    fn move_towards(&mut self, path: &[usize], neighbour: usize, dir: Direction) {
        let Some((index, parent)) = path.split_last() else {
            return;
        };
        let Some(root) = &mut self.root else { return };
        let group = root.group_at_mut(parent);

        if group.len() > 2 {
            // M6. The neighbour moves up if the node was before it.
            let neighbour = neighbour - usize::from(neighbour > *index);
            if let Some(node) = self.take(path) {
                let target = [parent, &[neighbour]].concat();
                self.edit(&target, |old| old.split(node, dir.opposite()));
            }
            return;
        }
        match (&group.nodes()[*index], &group.nodes()[neighbour]) {
            (Node::Window(w), Node::Stack(_)) => {
                let w = *w;
                self.take(path);
                // The pair is gone, so the stack is where it was.
                if let Some(root) = &mut self.root
                    && let Node::Stack(stack) = root.at_mut(parent)
                {
                    match dir {
                        Direction::Right => stack.insert(0, w),
                        _ => stack.push(w),
                    }
                }
                self.focus_window(w); // M3
            }
            (_, Node::Group(_)) => {
                if let Some(node) = self.take(path) {
                    self.enter_group(parent, node, dir); // M4
                }
            }
            _ => group.reverse(), // M5
        }
    }

    fn enter_group(&mut self, path: &[usize], node: Node<W>, dir: Direction) {
        let Some(root) = &mut self.root else { return };
        let group = root.group_at_mut(path);
        let len = group.len();
        if group.axis() == dir.axis() {
            group.insert(if dir.is_forward() { 0 } else { len }, node);
        } else if len.is_multiple_of(2) {
            group.insert(len / 2, node);
        } else {
            let middle = [path, &[len / 2]].concat();
            self.edit(&middle, |old| old.split(node, dir.opposite()));
        }
    }

    // §4: focus

    /// Super+arrow. A walk over the tree; rectangles only pick between the
    /// children of a group that runs across the direction.
    pub fn focus_direction(&mut self, dir: Direction, frame: &Frame) -> Outcome {
        if self.focus_tab(dir) {
            return Outcome::Handled;
        }
        match self.neighbour(dir, frame, None) {
            Some((_, front)) => {
                if let Some(w) = front {
                    self.focus_window(w);
                }
                Outcome::Handled
            }
            None => Outcome::Edge,
        }
    }

    /// Goes to the next tab. At the last one it returns false, having gone back
    /// to the tab this press began with.
    fn focus_tab(&mut self, dir: Direction) -> bool {
        let Some(stack) = self.focused_tab_stack() else {
            return false;
        };
        let next = stack.towards(dir).map(|i| stack.tabs()[i]);
        if next.is_none() {
            stack.restore_tab();
        }
        let w = next.unwrap_or(stack.active());
        self.focus_window(w);
        next.is_some()
    }

    /// The leaf beside the focused node and the window it shows. `stop` counts
    /// as a leaf too.
    fn neighbour(
        &self,
        dir: Direction,
        frame: &Frame,
        stop: Option<Key<W>>,
    ) -> Option<(Key<W>, Option<W>)> {
        let root = self.root.as_ref()?;
        let path = self.focused_path()?;
        let layout = self.layout(frame);
        let from = layout.get(root.at(&path).key())?;
        let entered = (0..path.len()).rev().find_map(|depth| {
            let group = root.group_at(&path[..depth]);
            if group.axis() != dir.axis() {
                return None;
            }
            let sibling = beside(path[depth], group.len(), dir)?;
            Some(&group.nodes()[sibling])
        })?;
        let node = descend(entered, from, dir, &layout, stop);
        Some((node.key(), node.front()))
    }

    // §5: orientation

    /// Super+O: flips the group the focused node is in.
    pub fn toggle_orientation(&mut self) {
        if let Some(path) = self.focused_path()
            && let Some((_, parent)) = path.split_last()
            && let Some(root) = &mut self.root
        {
            root.group_at_mut(parent).flip();
        }
    }

    // §6: resizing

    /// The closest split at one of `edges` of the node at `path`: its group,
    /// the child of it that `path` goes through, and the edge.
    fn split_beside<'p>(
        &self,
        path: &'p [usize],
        edges: &[Direction],
    ) -> Option<(&'p [usize], usize, Direction)> {
        const ORDER: [Direction; 4] = [
            Direction::Left,
            Direction::Right,
            Direction::Up,
            Direction::Down,
        ];
        let root = self.root.as_ref()?;
        (0..path.len()).rev().find_map(|depth| {
            let group = root.group_at(&path[..depth]);
            let edge = ORDER.into_iter().find(|edge| {
                edges.contains(edge)
                    && edge.axis() == group.axis()
                    && beside(path[depth], group.len(), *edge).is_some()
            })?;
            Some((&path[..depth], path[depth], edge))
        })
    }

    /// The lengths on both sides of the split after child `index`. None if the
    /// two are too small to be resized.
    fn pair_at(&self, group: &[usize], index: usize, frame: &Frame) -> Option<(i32, i32)> {
        let g = self.root.as_ref()?.group_at(group);
        let lengths = g.lengths(self.slot_at(group, frame).length(g.axis()));
        let (a, b) = (lengths[index], lengths[index + 1]);
        (a + b >= 2 * min_length(g.axis())).then_some((a, b))
    }

    /// One step of keyboard resizing: moves the focused node's `edge` by `px`.
    pub fn resize(&mut self, edge: Direction, grow: Grow, px: i32, frame: &Frame) {
        let Some(path) = self.focused_path() else {
            return;
        };
        let Some((group, child, _)) = self.split_beside(&path, &[edge]) else {
            return;
        };
        let index = if edge.is_forward() { child } else { child - 1 };
        let Some((a, b)) = self.pair_at(group, index, frame) else {
            return;
        };
        let first_grows = edge.is_forward() == (grow == Grow::Outwards);
        let shrinking = if first_grows { b } else { a };
        let px = px.min(shrinking - min_length(edge.axis()));
        if px <= 0 {
            return;
        }
        if let Some(root) = &mut self.root {
            let first = if first_grows { a + px } else { a - px };
            split_at(root.group_at_mut(group), index, first, a + b);
        }
    }

    /// Starts dragging the split at one of `edges` of the leaf `w` is in.
    pub fn start_split_drag(&self, w: W, edges: &[Direction], frame: &Frame) -> Option<SplitDrag> {
        let root = self.root.as_ref()?;
        let path = root.find_leaf(w)?;
        let (group, child, edge) = self.split_beside(&path, edges)?;
        let index = if edge.is_forward() { child } else { child - 1 };
        let start = self.pair_at(group, index, frame)?;
        let group = root.group_at(group);
        Some(SplitDrag {
            group: group.id(),
            children: group.len(),
            index,
            axis: group.axis(),
            start,
        })
    }

    /// `delta` is the pointer's total travel along the split's axis.
    pub fn drag_split(&mut self, drag: &SplitDrag, delta: i32) {
        let Some(root) = &mut self.root else { return };
        let Some(path) = root.find(Key::Group(drag.group)) else {
            return;
        };
        let group = root.group_at_mut(&path);
        if group.len() != drag.children {
            return;
        }
        let (a, b) = drag.start;
        // One that starts out below the minimum doesn't jump up to it.
        let min = min_length(drag.axis);
        let first = (a + delta).clamp(min.min(a), a + b - min.min(b));
        split_at(group, drag.index, first, a + b);
    }

    // §7: selection

    /// Super+U: select one level more.
    pub fn select_out(&mut self) {
        if let Some(stack) = self.focused_tab_stack() {
            self.focus = Some(Focus::Stack(stack.id()));
            return;
        }
        let Some(path) = self.focused_path() else {
            return;
        };
        let (Some(root), Some((index, parent))) = (&self.root, path.split_last()) else {
            return;
        };
        let group = root.group_at(parent);
        let mut trail = match self.focus.take() {
            Some(Focus::Group { trail, .. }) => trail,
            _ => Vec::new(),
        };
        trail.push(group.nodes()[*index].key());
        self.focus = Some(Focus::Group {
            id: group.id(),
            trail,
        });
    }

    /// Super+I: back in, the way we came.
    pub fn select_in(&mut self) {
        match self.focus.clone() {
            Some(Focus::Stack(id)) => {
                if let Some(w) = self.stack(id).map(Stack::active) {
                    self.focus_window(w);
                }
            }
            Some(Focus::Group { id, mut trail }) => {
                let Some(Node::Group(group)) = self.node(Key::Group(id)) else {
                    return;
                };
                let children = || group.nodes().iter().map(Node::key);
                let next = trail
                    .pop()
                    .filter(|key| children().any(|child| child == *key))
                    .unwrap_or(group.nodes()[0].key());
                self.focus_node(next, trail);
            }
            Some(Focus::Window(_)) | None => {}
        }
    }

    // §8: stacks

    /// Super+S: window to stack, stack to windows, selection to one stack.
    pub fn toggle_stack(&mut self, frame: &Frame) {
        let Some(path) = self.focused_path() else {
            return;
        };
        let Some(root) = &self.root else { return };
        match root.at(&path) {
            Node::Window(w) => {
                let stack = Node::Stack(Stack::of(*w, []));
                self.edit(&path, |_| stack);
            }
            Node::Stack(stack) => {
                let size = self.slot_at(&path, frame).trim(half_gaps(frame)).size();
                let (active, tabs) = (stack.active(), stack.tabs().to_vec());
                let first_split = after(Axis::along_longer(size));
                let Some(unstacked) = nest(&tabs, first_split) else {
                    return;
                };
                let key = unstacked.key();
                self.edit(&path, |_| unstacked);
                self.focus_node(key, vec![Key::Window(active)]);
            }
            Node::Group(_) => {
                let windows = root.at(&path).windows();
                let Some((first, rest)) = windows.split_first() else {
                    return;
                };
                let stack = Node::Stack(Stack::of(*first, rest.iter().copied()));
                self.edit(&path, |_| stack);
                self.focus_window(*first);
            }
        }
    }

    // §11: swapping

    /// Super+X going down: remembers what is focused as the thing to swap.
    pub fn start_swap(&self) -> Option<Swap<W>> {
        self.focus.clone().map(Swap)
    }

    /// Super+arrow while Super+X is held. The source is never a target, so
    /// this goes past the other tabs of the stack it is in.
    pub fn focus_for_swap(&mut self, swap: &Swap<W>, dir: Direction, frame: &Frame) -> Outcome {
        let on_source = self.focus.as_ref().is_some_and(|f| swap.is_source(f));
        if !on_source && self.focus_tab(dir) {
            return Outcome::Handled;
        }
        let source = self
            .path_of(&swap.0)
            .and_then(|path| Some(self.root.as_ref()?.at(&path).key()));
        match self.neighbour(dir, frame, source) {
            None => return Outcome::Edge,
            Some((key, _)) if Some(key) == source => match swap.0.clone() {
                Focus::Window(w) => self.focus_window(w),
                whole => self.focus = Some(whole),
            },
            Some((_, Some(w))) => self.focus_window(w),
            Some((_, None)) => {}
        }
        Outcome::Handled
    }

    /// Super+X let go: swaps the source with what is focused by then. Slots
    /// keep their sizes, and a tab swaps on its own. Focus stays on the source.
    pub fn commit_swap(&mut self, swap: Swap<W>) {
        let Some(target) = self.focus.clone() else {
            return;
        };
        if swap.is_source(&target) {
            return;
        }
        let Swap(source) = swap;
        let (Some(from), Some(to)) = (self.path_of(&source), self.path_of(&target)) else {
            return;
        };
        let Some(root) = &mut self.root else { return };
        if let (Focus::Window(a), Focus::Window(b)) = (&source, &target) {
            root.exchange(*a, *b);
            self.focus_window(*a);
            return;
        }
        if from.starts_with(&to) || to.starts_with(&from) {
            return;
        }
        let (moving, other) = (root.at(&from).clone(), root.at(&to).clone());
        match (&source, &target, &moving, &other) {
            (Focus::Window(tab), _, Node::Stack(_), _) => {
                *root.at_mut(&to) = Node::Window(*tab);
                put_in_tab(root.at_mut(&from), *tab, &other);
                self.focus_window(*tab);
            }
            (_, Focus::Window(tab), _, Node::Stack(_)) => {
                *root.at_mut(&from) = Node::Window(*tab);
                put_in_tab(root.at_mut(&to), *tab, &moving);
                // The source isn't a node any more, so its window has to do.
                self.focus_window(moving.front().unwrap_or(moving.first()));
            }
            _ => {
                *root.at_mut(&from) = other;
                *root.at_mut(&to) = moving;
                match source {
                    Focus::Window(w) => self.focus_window(w),
                    whole => self.focus = Some(whole),
                }
            }
        }
    }
}

/// Gives child `index` `first` of the `both` px it shares with the next one.
fn split_at<W: Copy + Eq>(group: &mut Group<W>, index: usize, first: i32, both: i32) {
    let share = group.weights()[index] + group.weights()[index + 1];
    group.set_split(index, share * f64::from(first) / f64::from(both));
}

/// Unstacking puts every tab into the one before it. COSMIC doesn't lay out in
/// between, so only the first split follows the shape of the slot; the others
/// see a square placeholder and become columns.
fn nest<W: Copy + Eq>(tabs: &[W], first_split: Direction) -> Option<Node<W>> {
    let (first, rest) = tabs.split_first()?;
    Some(match nest(rest, Direction::Down) {
        Some(inner) => Node::Window(*first).split(inner, first_split),
        None => Node::Window(*first),
    })
}

/// W3: a node's windows take the place of one tab.
fn put_in_tab<W: Copy + Eq>(stack: &mut Node<W>, tab: W, node: &Node<W>) {
    let windows = node.windows();
    if let (Node::Stack(stack), Some((first, rest))) = (stack, windows.split_first()) {
        stack.replace(tab, *first, rest.iter().copied());
    }
}
