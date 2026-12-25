//! The tree itself. A [`Group`] cannot hold fewer than two children and a
//! [`Stack`] cannot be empty, so "flatten the leftovers" is not a step anyone
//! can forget: taking a child out of a pair hands back the survivor.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::geometry::{Axis, Direction, Rect};

/// Ids are unique in the whole process, not per tree, because nodes keep
/// theirs when they move to another tree.
fn fresh_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GroupId(u64);

impl GroupId {
    pub(crate) fn fresh() -> Self {
        Self(fresh_id())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StackId(u64);

/// Names a node for as long as it lives, wherever it moves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key<W> {
    /// A window that is a node of its own, not a tab.
    Window(W),
    Stack(StackId),
    Group(GroupId),
}

#[derive(Debug, Clone)]
pub enum Node<W> {
    Window(W),
    Stack(Stack<W>),
    Group(Group<W>),
}

#[derive(Debug, Clone)]
pub struct Stack<W> {
    id: StackId,
    /// Never empty.
    tabs: Vec<W>,
    /// Always a valid index.
    active: usize,
    /// The active index when the modifiers last changed. An index and not a
    /// window, so it may have gone out of range since.
    before_press: Option<usize>,
}

impl<W: Copy + Eq> Stack<W> {
    pub(crate) fn of(first: W, rest: impl IntoIterator<Item = W>) -> Self {
        Self {
            id: StackId(fresh_id()),
            tabs: std::iter::once(first).chain(rest).collect(),
            active: 0,
            before_press: None,
        }
    }

    pub fn id(&self) -> StackId {
        self.id
    }

    pub fn tabs(&self) -> &[W] {
        &self.tabs
    }

    pub fn active_index(&self) -> usize {
        self.active
    }

    pub fn active(&self) -> W {
        self.tabs[self.active]
    }

    /// Brings `w` to the front, if it is here.
    pub(crate) fn activate(&mut self, w: W) {
        if let Some(i) = self.tabs.iter().position(|t| *t == w) {
            self.active = i;
        }
    }

    /// Adds a tab, which becomes the active one.
    pub(crate) fn insert(&mut self, at: usize, w: W) {
        self.tabs.insert(at, w);
        self.active = at;
    }

    pub(crate) fn push(&mut self, w: W) {
        self.insert(self.tabs.len(), w);
    }

    /// Takes out a tab that isn't the only one. False if it is: then the whole
    /// stack has to go. The active index stays, not the active window.
    #[must_use]
    pub(crate) fn remove(&mut self, w: W) -> bool {
        if self.tabs.len() == 1 {
            return false;
        }
        self.tabs.retain(|t| *t != w);
        self.active = self.active.min(self.tabs.len() - 1);
        true
    }

    /// Takes out the active tab for a move, unless it is the only one.
    pub(crate) fn pull_active(&mut self) -> Option<W> {
        if self.tabs.len() == 1 {
            return None;
        }
        let w = self.tabs.remove(self.active);
        self.active = self.active.min(self.tabs.len() - 1);
        self.restore_tab();
        Some(w)
    }

    /// The tab next to the active one. Tabs only go sideways.
    pub(crate) fn towards(&self, dir: Direction) -> Option<usize> {
        match dir.axis() {
            Axis::Row => beside(self.active, self.tabs.len(), dir),
            Axis::Column => None,
        }
    }

    /// Moves the active tab to the place of another.
    pub(crate) fn reorder_active(&mut self, to: usize) {
        self.tabs.swap(self.active, to);
        self.active = to;
    }

    pub(crate) fn note_tab(&mut self) {
        self.before_press = Some(self.active);
    }

    /// Back to the tab that was active when the modifiers last changed.
    pub(crate) fn restore_tab(&mut self) {
        if let Some(i) = self.before_press.filter(|i| *i < self.tabs.len()) {
            self.active = i;
        }
    }

    /// Puts `first` and `rest` where the tab `old` was.
    pub(crate) fn replace(&mut self, old: W, first: W, rest: impl IntoIterator<Item = W>) {
        if let Some(i) = self.tabs.iter().position(|t| *t == old) {
            self.tabs.splice(i..=i, std::iter::once(first).chain(rest));
            self.active = i;
        }
    }
}

#[derive(Debug, Clone)]
pub struct Group<W> {
    id: GroupId,
    axis: Axis,
    /// At least two.
    nodes: Vec<Node<W>>,
    /// As many as `nodes`, all positive, summing to 1.
    weights: Vec<f64>,
}

impl<W: Copy + Eq> Group<W> {
    pub fn id(&self) -> GroupId {
        self.id
    }

    pub fn axis(&self) -> Axis {
        self.axis
    }

    pub fn nodes(&self) -> &[Node<W>] {
        &self.nodes
    }

    /// Each child's share of the group, summing to 1.
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    #[allow(clippy::len_without_is_empty, reason = "a group is never empty")]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Children's lengths in px along the axis. Rounding ends up in the last.
    pub fn lengths(&self, total: i32) -> Vec<i32> {
        let mut left = total;
        let mut out: Vec<i32> = self
            .weights
            .iter()
            .map(|w| {
                let px = ((w * f64::from(total)).round() as i32).min(left);
                left -= px;
                px
            })
            .collect();
        if let Some(last) = out.last_mut() {
            *last += left;
        }
        out
    }

    #[doc(hidden)]
    pub fn from_parts(axis: Axis, children: Vec<(f64, Node<W>)>) -> Option<Self> {
        if children.len() < 2 || !children.iter().all(|(w, _)| w.is_finite() && *w > 0.0) {
            return None;
        }
        let (weights, nodes) = children.into_iter().unzip();
        let mut group = Self {
            id: GroupId::fresh(),
            axis,
            nodes,
            weights,
        };
        group.normalise();
        Some(group)
    }

    fn normalise(&mut self) {
        let sum: f64 = self.weights.iter().sum();
        for w in &mut self.weights {
            *w /= sum;
        }
    }

    /// Cuts `rect` up for the children.
    pub(crate) fn slots(&self, rect: Rect) -> Vec<Rect> {
        let mut offset = 0;
        self.lengths(rect.length(self.axis))
            .into_iter()
            .map(|len| {
                let slot = match self.axis {
                    Axis::Row => Rect::new(rect.x + offset, rect.y, len, rect.h),
                    Axis::Column => Rect::new(rect.x, rect.y + offset, rect.w, len),
                };
                offset += len;
                slot
            })
            .collect()
    }

    pub(crate) fn flip(&mut self) {
        self.axis = self.axis.flipped();
    }

    /// Children trade places and keep their own sizes.
    pub(crate) fn reverse(&mut self) {
        self.nodes.reverse();
        self.weights.reverse();
    }

    /// A new child gets an equal share, the others make room in proportion.
    pub(crate) fn insert(&mut self, at: usize, node: Node<W>) {
        self.insert_with_share_at(at, at, node);
    }

    /// Next to child `c`, for a node that climbed out of it. Going forward,
    /// COSMIC gives the fresh share to `c` and `c`'s old one to the node.
    pub(crate) fn insert_climbed(&mut self, c: usize, dir: Direction, node: Node<W>) {
        let at = if dir.is_forward() { c + 1 } else { c };
        self.insert_with_share_at(at, c, node);
    }

    fn insert_with_share_at(&mut self, at: usize, share_at: usize, node: Node<W>) {
        let n = self.nodes.len() as f64;
        for w in &mut self.weights {
            *w *= n / (n + 1.0);
        }
        self.weights.insert(share_at, 1.0 / (n + 1.0));
        self.nodes.insert(at, node);
    }

    /// Moves the split after child `i` so that `i` gets `share`. Nobody but
    /// the two beside the split changes.
    pub(crate) fn set_split(&mut self, i: usize, share: f64) {
        let both = self.weights[i] + self.weights[i + 1];
        if share > 0.0 && share < both {
            self.weights[i] = share;
            self.weights[i + 1] = both - share;
        }
    }

    /// Takes the node at `path` out of child `i`, or child `i` itself.
    fn take(mut self, i: usize, path: &[usize]) -> (Node<W>, Node<W>) {
        let (rest, taken) = self.nodes.remove(i).take(path);
        if let Some(child) = rest {
            self.nodes.insert(i, child);
            return (Node::Group(self), taken);
        }
        self.weights.remove(i);
        if self.nodes.len() == 1 {
            return (self.nodes.remove(0), taken);
        }
        self.normalise();
        (Node::Group(self), taken)
    }
}

/// The index next to `i` in that direction, among `len`.
pub(crate) fn beside(i: usize, len: usize, dir: Direction) -> Option<usize> {
    if dir.is_forward() {
        Some(i + 1).filter(|i| *i < len)
    } else {
        i.checked_sub(1)
    }
}

/// Child indices from the root down. Taking out a node leaves the paths of all
/// its ancestors pointing at the same slots, even where one collapses.
///
/// Methods taking one expect it to come from [`Node::find`] on the same tree.
pub(crate) type Path = Vec<usize>;

impl<W: Copy + Eq> Node<W> {
    pub fn key(&self) -> Key<W> {
        match self {
            Node::Window(w) => Key::Window(*w),
            Node::Stack(s) => Key::Stack(s.id),
            Node::Group(g) => Key::Group(g.id),
        }
    }

    #[doc(hidden)]
    pub fn stack(tabs: Vec<W>, active: usize) -> Option<Self> {
        let (first, rest) = tabs.split_first()?;
        let mut stack = Stack::of(*first, rest.iter().copied());
        stack.active = active.min(rest.len());
        Some(Node::Stack(stack))
    }

    /// Every window, in tree order, tabs in tab order.
    pub fn windows(&self) -> Vec<W> {
        match self {
            Node::Window(w) => vec![*w],
            Node::Stack(s) => s.tabs.clone(),
            Node::Group(g) => g.nodes.iter().flat_map(Node::windows).collect(),
        }
    }

    /// The first window. Every node has one.
    pub(crate) fn first(&self) -> W {
        match self {
            Node::Window(w) => *w,
            Node::Stack(s) => s.tabs[0],
            Node::Group(g) => g.nodes[0].first(),
        }
    }

    /// The window a leaf shows. A group has no such thing.
    pub(crate) fn front(&self) -> Option<W> {
        match self {
            Node::Window(w) => Some(*w),
            Node::Stack(s) => Some(s.active()),
            Node::Group(_) => None,
        }
    }

    pub(crate) fn find(&self, key: Key<W>) -> Option<Path> {
        self.search(&|node| node.key() == key)
    }

    /// The leaf a window is in: itself, or its stack.
    pub(crate) fn find_leaf(&self, w: W) -> Option<Path> {
        self.search(&|node| match node {
            Node::Window(x) => *x == w,
            Node::Stack(s) => s.tabs.contains(&w),
            Node::Group(_) => false,
        })
    }

    fn search(&self, wanted: &impl Fn(&Self) -> bool) -> Option<Path> {
        if wanted(self) {
            return Some(Path::new());
        }
        let Node::Group(g) = self else { return None };
        g.nodes.iter().enumerate().find_map(|(i, child)| {
            let mut path = child.search(wanted)?;
            path.insert(0, i);
            Some(path)
        })
    }

    fn as_group(&self) -> &Group<W> {
        match self {
            Node::Group(g) => g,
            _ => unreachable!("only groups have children"),
        }
    }

    fn as_group_mut(&mut self) -> &mut Group<W> {
        match self {
            Node::Group(g) => g,
            _ => unreachable!("only groups have children"),
        }
    }

    pub(crate) fn at(&self, path: &[usize]) -> &Self {
        path.iter().fold(self, |n, i| &n.as_group().nodes[*i])
    }

    pub(crate) fn at_mut(&mut self, path: &[usize]) -> &mut Self {
        path.iter()
            .fold(self, |n, i| &mut n.as_group_mut().nodes[*i])
    }

    /// The group at a path that is known to go on below it.
    pub(crate) fn group_at(&self, path: &[usize]) -> &Group<W> {
        self.at(path).as_group()
    }

    pub(crate) fn group_at_mut(&mut self, path: &[usize]) -> &mut Group<W> {
        self.at_mut(path).as_group_mut()
    }

    pub(crate) fn stacks_mut(&mut self, f: &mut impl FnMut(&mut Stack<W>)) {
        match self {
            Node::Window(_) => {}
            Node::Stack(s) => f(s),
            Node::Group(g) => g.nodes.iter_mut().for_each(|n| n.stacks_mut(f)),
        }
    }

    /// Two windows trade places, tabs or not. Everything else stays put.
    pub(crate) fn exchange(&mut self, a: W, b: W) {
        let swap = |w: &mut W| {
            if *w == a {
                *w = b;
            } else if *w == b {
                *w = a;
            }
        };
        match self {
            Node::Window(w) => swap(w),
            Node::Stack(s) => s.tabs.iter_mut().for_each(swap),
            Node::Group(g) => g.nodes.iter_mut().for_each(|n| n.exchange(a, b)),
        }
    }

    /// What is left without the node at `path`, and that node.
    pub(crate) fn take(self, path: &[usize]) -> (Option<Self>, Self) {
        match (path.split_first(), self) {
            (Some((i, below)), Node::Group(g)) => {
                let (rest, taken) = g.take(*i, below);
                (Some(rest), taken)
            }
            (_, node) => (None, node),
        }
    }

    /// Replaces the node at `path` by what `f` makes of it, in the same slot.
    pub(crate) fn edit(self, path: &[usize], f: impl FnOnce(Self) -> Self) -> Self {
        match (path.split_first(), self) {
            (Some((i, below)), Node::Group(mut g)) => {
                let child = g.nodes.remove(*i).edit(below, f);
                g.nodes.insert(*i, child);
                Node::Group(g)
            }
            (_, node) => f(node),
        }
    }

    /// Shares this node's place half and half with `other`, which goes on the
    /// `side` given. This always nests, also in a group along the same axis.
    pub(crate) fn split(self, other: Self, side: Direction) -> Self {
        self.split_as(GroupId::fresh(), other, side)
    }

    pub(crate) fn split_as(self, id: GroupId, other: Self, side: Direction) -> Self {
        let nodes = if side.is_forward() {
            vec![self, other]
        } else {
            vec![other, self]
        };
        Node::Group(Group {
            id,
            axis: side.axis(),
            nodes,
            weights: vec![0.5, 0.5],
        })
    }
}

/// Where every node of a tree goes, parents before children.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout<W> {
    rects: Vec<(Key<W>, Rect)>,
}

impl<W: Copy + Eq> Layout<W> {
    pub(crate) fn new() -> Self {
        Self { rects: Vec::new() }
    }

    pub(crate) fn push(&mut self, key: Key<W>, rect: Rect) {
        self.rects.push((key, rect));
    }

    pub fn get(&self, key: Key<W>) -> Option<Rect> {
        self.iter().find(|(k, _)| *k == key).map(|(_, r)| r)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Key<W>, Rect)> + '_ {
        self.rects.iter().copied()
    }
}
