//! The tree itself. A [`Group`] cannot hold fewer than two children and a
//! [`Stack`] cannot be empty, so "flatten the leftovers" is not a step anyone
//! can forget: taking a child out of a pair hands back the survivor.

use std::sync::atomic::{AtomicU64, Ordering};

use crate::geometry::{Axis, Direction, Gaps, Rect, Sides};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn next_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GroupId(u64);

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
    /// The tab that was active when a modifier press first touched this stack.
    /// Leaving the stack puts that tab back.
    pub(crate) remembered: Option<Remembered>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Remembered {
    pub press: u64,
    pub index: usize,
}

pub(crate) enum StackRest<W> {
    Stack(Stack<W>),
    /// The removed tab was the last one.
    Gone,
}

impl<W: Copy + Eq> Stack<W> {
    pub(crate) fn new(first: W, rest: impl IntoIterator<Item = W>) -> Self {
        let mut tabs = vec![first];
        tabs.extend(rest);
        Self {
            id: StackId(next_id()),
            tabs,
            active: 0,
            remembered: None,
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

    pub(crate) fn position(&self, w: W) -> Option<usize> {
        self.tabs.iter().position(|t| *t == w)
    }

    pub(crate) fn activate(&mut self, index: usize) {
        self.active = index.min(self.tabs.len() - 1);
    }

    pub(crate) fn remember(&mut self, press: u64) -> usize {
        match self.remembered {
            Some(r) if r.press == press => r.index,
            _ => {
                self.remembered = Some(Remembered {
                    press,
                    index: self.active,
                });
                self.active
            }
        }
    }

    pub(crate) fn insert(&mut self, at: usize, w: W) {
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, w);
        self.active = at;
    }

    pub(crate) fn push(&mut self, w: W) {
        self.insert(self.tabs.len(), w);
    }

    pub(crate) fn swap_active_with(&mut self, other: usize) {
        self.tabs.swap(self.active, other);
        self.active = other;
    }

    pub(crate) fn replace(&mut self, index: usize, with: &[W]) {
        self.tabs.splice(index..=index, with.iter().copied());
        self.active = self.active.min(self.tabs.len() - 1);
    }

    /// Keeps the active *index*, as COSMIC does, not the active window.
    pub(crate) fn remove(mut self, index: usize) -> StackRest<W> {
        if self.tabs.len() == 1 {
            return StackRest::Gone;
        }
        self.tabs.remove(index);
        self.active = self.active.min(self.tabs.len() - 1);
        let len = self.tabs.len();
        self.remembered.take_if(|r| r.index >= len);
        StackRest::Stack(self)
    }
}

#[derive(Debug, Clone)]
pub struct Group<W> {
    id: GroupId,
    axis: Axis,
    /// Parallel vectors, equally long, never shorter than two. The weights
    /// sum to 1. They are separate because COSMIC does not always move a
    /// size together with its window (see [`Group::insert_split`]).
    nodes: Vec<Node<W>>,
    weights: Vec<f64>,
}

impl<W: Copy + Eq> Group<W> {
    pub(crate) fn pair(axis: Axis, first: Node<W>, second: Node<W>) -> Self {
        Self {
            id: GroupId(next_id()),
            axis,
            nodes: vec![first, second],
            weights: vec![0.5, 0.5],
        }
    }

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

    pub(crate) fn flip(&mut self) {
        self.axis = self.axis.flipped();
    }

    pub(crate) fn insert(&mut self, at: usize, node: Node<W>) {
        self.insert_split(at, at, node);
    }

    /// The new share (`1 / (n + 1)`) goes in at `weight_at`, the node at
    /// `node_at`. COSMIC lets the two differ when a window leaves a group
    /// forwards, and the neighbour ends up with the fresh share.
    pub(crate) fn insert_split(&mut self, weight_at: usize, node_at: usize, node: Node<W>) {
        let n = self.nodes.len() as f64;
        for w in &mut self.weights {
            *w *= n / (n + 1.0);
        }
        self.weights.insert(weight_at, 1.0 / (n + 1.0));
        self.nodes.insert(node_at, node);
    }

    /// Swaps two children, each keeping its own size.
    pub(crate) fn swap_with_sizes(&mut self, a: usize, b: usize) {
        self.nodes.swap(a, b);
        self.weights.swap(a, b);
    }

    /// Takes a child out and gives its space to the others in proportion.
    /// What is left is the group, or the survivor if it was a pair.
    pub(crate) fn remove(mut self, index: usize) -> (Node<W>, Node<W>) {
        let removed = self.nodes.remove(index);
        let share = self.weights.remove(index);
        if self.nodes.len() == 1 {
            return (removed, self.nodes.remove(0));
        }
        for w in &mut self.weights {
            *w /= 1.0 - share;
        }
        (removed, Node::Group(self))
    }

    /// Children's lengths in px along the axis. Rounding ends up in the last.
    pub fn lengths(&self, total: i32) -> Vec<i32> {
        let mut out: Vec<i32> = self
            .weights
            .iter()
            .map(|w| (w * f64::from(total)).round() as i32)
            .collect();
        let sum: i32 = out.iter().sum();
        if let Some(last) = out.last_mut() {
            *last += total - sum;
        }
        out
    }

    pub(crate) fn set_lengths(&mut self, lengths: &[i32]) {
        debug_assert_eq!(lengths.len(), self.weights.len());
        let total: i32 = lengths.iter().sum();
        if total > 0 {
            self.weights = lengths
                .iter()
                .map(|l| f64::from(*l) / f64::from(total))
                .collect();
        }
    }

    pub(crate) fn neighbour(&self, index: usize, dir: Direction) -> Option<usize> {
        if dir.is_forward() {
            Some(index + 1).filter(|i| *i < self.nodes.len())
        } else {
            index.checked_sub(1)
        }
    }

    #[doc(hidden)]
    pub fn from_parts(axis: Axis, children: Vec<(f64, Node<W>)>) -> Option<Self> {
        if children.len() < 2 {
            return None;
        }
        let total: f64 = children.iter().map(|(w, _)| w).sum();
        let (weights, nodes) = children.into_iter().map(|(w, n)| (w / total, n)).unzip();
        Some(Self {
            id: GroupId(next_id()),
            axis,
            nodes,
            weights,
        })
    }
}

/// Child indices from the root down.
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
        let mut stack = Stack::new(*first, rest.iter().copied());
        stack.activate(active);
        Some(Node::Stack(stack))
    }

    pub(crate) fn at(&self, path: &[usize]) -> &Node<W> {
        match (path, self) {
            ([i, rest @ ..], Node::Group(g)) => g.nodes[*i].at(rest),
            _ => self,
        }
    }

    pub(crate) fn at_mut(&mut self, path: &[usize]) -> &mut Node<W> {
        match (path, self) {
            ([i, rest @ ..], Node::Group(g)) => g.nodes[*i].at_mut(rest),
            (_, node) => node,
        }
    }

    pub(crate) fn group_at(&self, path: &[usize]) -> Option<&Group<W>> {
        match self.at(path) {
            Node::Group(g) => Some(g),
            _ => None,
        }
    }

    pub(crate) fn group_at_mut(&mut self, path: &[usize]) -> Option<&mut Group<W>> {
        match self.at_mut(path) {
            Node::Group(g) => Some(g),
            _ => None,
        }
    }

    fn search(&self, hit: &impl Fn(&Node<W>) -> bool) -> Option<Path> {
        if hit(self) {
            return Some(Vec::new());
        }
        let Node::Group(g) = self else { return None };
        g.nodes.iter().enumerate().find_map(|(i, n)| {
            let mut path = n.search(hit)?;
            path.insert(0, i);
            Some(path)
        })
    }

    pub(crate) fn find(&self, key: Key<W>) -> Option<Path> {
        self.search(&|n| n.key() == key)
    }

    /// The leaf holding `w`: its own node, or the stack it is a tab of.
    pub(crate) fn leaf_of(&self, w: W) -> Option<Path> {
        self.search(&|n| match n {
            Node::Window(x) => *x == w,
            Node::Stack(s) => s.position(w).is_some(),
            Node::Group(_) => false,
        })
    }

    /// Every window, in tree order, tabs in tab order.
    pub fn windows(&self) -> Vec<W> {
        match self {
            Node::Window(w) => vec![*w],
            Node::Stack(s) => s.tabs.clone(),
            Node::Group(g) => g.nodes.iter().flat_map(Node::windows).collect(),
        }
    }

    /// Replaces the node at `path` with `f` of it. Its slot, and so its size,
    /// stays what it was.
    pub(crate) fn rewrite(self, path: &[usize], f: impl FnOnce(Node<W>) -> Node<W>) -> Node<W> {
        match (path, self) {
            ([i, rest @ ..], Node::Group(mut g)) => {
                let child = g.nodes.remove(*i);
                g.nodes.insert(*i, child.rewrite(rest, f));
                Node::Group(g)
            }
            (_, node) => f(node),
        }
    }

    /// Takes the node at `path` out. The rest is `None` only if that was the
    /// whole tree.
    pub(crate) fn extract(self, path: &[usize]) -> (Node<W>, Option<Node<W>>) {
        match (path, self) {
            ([i], Node::Group(g)) => {
                let (node, rest) = g.remove(*i);
                (node, Some(rest))
            }
            ([i, deeper @ ..], Node::Group(mut g)) => {
                let child = g.nodes.remove(*i);
                let (node, rest) = child.extract(deeper);
                match rest {
                    Some(rest) => g.nodes.insert(*i, rest),
                    None => unreachable!("a path this deep ends below a group"),
                }
                (node, Some(Node::Group(g)))
            }
            (_, node) => (node, None),
        }
    }

    /// `[self, other]`, or the other way round if `other` goes first.
    pub(crate) fn beside(self, other: Node<W>, side: Direction) -> Node<W> {
        let (first, second) = if side.is_forward() {
            (self, other)
        } else {
            (other, self)
        };
        Node::Group(Group::pair(side.axis(), first, second))
    }

    pub(crate) fn layout(&self, area: Rect, gaps: Gaps) -> Layout<W> {
        let mut out = Layout { slots: Vec::new() };
        // A side is `inner / 2` when something is across it, else all of it.
        self.place(
            area.inset(gaps.outer),
            Sides::all(gaps.inner),
            gaps,
            &mut out,
        );
        out
    }

    fn place(&self, area: Rect, trim: Sides, gaps: Gaps, out: &mut Layout<W>) {
        let Node::Group(g) = self else {
            out.slots.push((self.key(), area.trim(trim)));
            return;
        };
        out.slots.push((self.key(), area));
        let last = g.nodes.len() - 1;
        for (i, (node, rect)) in g.nodes.iter().zip(g.split(area)).enumerate() {
            let mut trim = trim;
            let (before, after) = match g.axis {
                Axis::Row => (Direction::Left, Direction::Right),
                Axis::Column => (Direction::Up, Direction::Down),
            };
            if i > 0 {
                trim.set(before, gaps.inner / 2);
            }
            if i < last {
                trim.set(after, gaps.inner / 2);
            }
            node.place(rect, trim, gaps, out);
        }
    }
}

impl<W: Copy + Eq> Group<W> {
    pub(crate) fn split(&self, area: Rect) -> Vec<Rect> {
        let mut at = 0;
        self.lengths(area.length(self.axis))
            .into_iter()
            .map(|len| {
                let rect = match self.axis {
                    Axis::Row => Rect::new(area.x + at, area.y, len, area.h),
                    Axis::Column => Rect::new(area.x, area.y + at, area.w, len),
                };
                at += len;
                rect
            })
            .collect()
    }
}

/// Where every node of a tree goes, parents before children.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout<W> {
    slots: Vec<(Key<W>, Rect)>,
}

impl<W: Copy + Eq> Layout<W> {
    pub(crate) fn empty() -> Self {
        Self { slots: Vec::new() }
    }

    pub(crate) fn push(&mut self, key: Key<W>, rect: Rect) {
        self.slots.push((key, rect));
    }

    pub fn get(&self, key: Key<W>) -> Option<Rect> {
        self.slots.iter().find(|(k, _)| *k == key).map(|(_, r)| *r)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Key<W>, Rect)> + '_ {
        self.slots.iter().copied()
    }
}
