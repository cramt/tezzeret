//! The tree notation of `docs/cosmic-tiling-rules.md`, both ways.

use cosmic_tree::{Axis, Focus, Group, Key, Node, Tiling};

pub type W = char;

struct Parser<'a> {
    rest: &'a str,
    focus: Option<Focus<W>>,
}

#[derive(Default, Clone, Copy)]
struct Marks {
    star: bool,
    plus: bool,
    weight: Option<f64>,
}

impl Parser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        self.rest = self.rest.trim_start();
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn weight(&mut self) -> Option<f64> {
        if !self.eat(":") {
            return None;
        }
        let end = self
            .rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '/'))
            .unwrap_or(self.rest.len());
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(match number.split_once('/') {
            Some((a, b)) => a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap(),
            None => number.parse().unwrap(),
        })
    }

    fn list(&mut self) -> Vec<(Node<W>, Marks)> {
        let mut out = Vec::new();
        while !self.eat("]") {
            out.push(self.node());
            self.eat(",");
        }
        out
    }

    fn node(&mut self) -> (Node<W>, Marks) {
        let mut marks = Marks {
            plus: self.eat("+"),
            ..Marks::default()
        };
        let node = if self.eat("stack[") {
            let tabs = self.list();
            let active = tabs.iter().position(|(_, m)| m.plus || m.star).unwrap_or(0);
            let tabs = tabs.iter().map(|(n, _)| n.windows()[0]).collect();
            Node::stack(tabs, active).unwrap()
        } else if let Some(axis) = [("row[", Axis::Row), ("column[", Axis::Column)]
            .into_iter()
            .find_map(|(token, axis)| self.eat(token).then_some(axis))
        {
            let children = self
                .list()
                .into_iter()
                .map(|(n, m)| (m.weight.unwrap_or(1.0), n))
                .collect();
            Node::Group(Group::from_parts(axis, children).unwrap())
        } else {
            self.rest = self.rest.trim_start();
            let name = self.rest.chars().next().expect("a window name");
            self.rest = &self.rest[name.len_utf8()..];
            Node::Window(name)
        };
        if self.eat("*") {
            marks.star = true;
            self.focus = Some(match node.key() {
                Key::Window(w) => Focus::Window(w),
                Key::Stack(id) => Focus::Stack(id),
                Key::Group(id) => Focus::Group {
                    id,
                    trail: Vec::new(),
                },
            });
        }
        marks.weight = self.weight();
        (node, marks)
    }
}

/// `history` lists windows most recent first, for cases that care.
pub fn parse(text: &str, history: &str) -> Tiling<W> {
    if text == "(empty)" {
        return Tiling::new();
    }
    let mut parser = Parser {
        rest: text,
        focus: None,
    };
    let (root, _) = parser.node();
    assert!(parser.rest.trim().is_empty(), "left over: {}", parser.rest);
    let mut recent: Vec<W> = match parser.focus {
        Some(Focus::Window(w)) if history.is_empty() => vec![w],
        _ => history.chars().collect(),
    };
    recent.retain(|w| root.windows().contains(w));
    Tiling::from_parts(Some(root), parser.focus, recent)
}

pub fn show(t: &Tiling<W>) -> String {
    match t.root() {
        Some(root) => node(root, t.focus()),
        None => "(empty)".into(),
    }
}

fn node(n: &Node<W>, focus: Option<&Focus<W>>) -> String {
    match n {
        Node::Window(w) => {
            let star = focus == Some(&Focus::Window(*w));
            format!("{w}{}", if star { "*" } else { "" })
        }
        Node::Stack(s) => {
            let tabs: Vec<_> = s
                .tabs()
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let focused = focus == Some(&Focus::Window(*w));
                    match (i == s.active_index(), focused) {
                        (true, true) => format!("{w}*"),
                        (true, false) => format!("+{w}"),
                        (false, true) => format!("{w}* (focused but hidden!)"),
                        (false, false) => w.to_string(),
                    }
                })
                .collect();
            let star = focus == Some(&Focus::Stack(s.id()));
            format!("stack[{}]{}", tabs.join(", "), if star { "*" } else { "" })
        }
        Node::Group(g) => {
            let name = match g.axis() {
                Axis::Row => "row",
                Axis::Column => "column",
            };
            let even = g
                .weights()
                .iter()
                .all(|w| (w - g.weights()[0]).abs() < 0.002);
            let children: Vec<_> = g
                .nodes()
                .iter()
                .zip(g.weights())
                .map(|(n, w)| {
                    let n = node(n, focus);
                    if even { n } else { format!("{n}:{w:.3}") }
                })
                .collect();
            let star = matches!(focus, Some(Focus::Group { id, .. }) if *id == g.id());
            format!(
                "{name}[{}]{}",
                children.join(", "),
                if star { "*" } else { "" }
            )
        }
    }
}

/// Same shape, same sizes, same active tabs, and same focus if `want` has one.
pub fn assert_same(id: &str, got: &Tiling<W>, want: &str) {
    let mut want = parse(want, "");
    if want.focus().is_none() {
        want = Tiling::from_parts(want.root().cloned(), None, vec![]);
        let got = Tiling::from_parts(got.root().cloned(), None, vec![]);
        assert_eq!(show(&got), show(&want), "{id}");
    } else {
        assert_eq!(show(got), show(&want), "{id}");
    }
}
