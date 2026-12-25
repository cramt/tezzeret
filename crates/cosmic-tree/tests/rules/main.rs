// SPDX-FileCopyrightText: 2026 Tessellate contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//
// Unlike the crate: the cases are copied from docs/cosmic-tiling-rules.md.

//! `docs/cosmic-tiling-rules.md`, case by case. Weights left out mean equal.

mod notation;

use std::collections::BTreeSet;

use cosmic_tree::{
    Arrival, Detached, Direction, Drag, Focus, Frame, Gaps, Grow, Key, Outcome, Point, Rect, Tiling,
};
use notation::{W, assert_same, parse};

const RULES: &str = include_str!("../../../../docs/cosmic-tiling-rules.md");

const SCREEN: Frame = frame(1920, 1080);

const fn frame(w: i32, h: i32) -> Frame {
    Frame {
        area: Rect::new(0, 0, w, h),
        output: (w, h),
        gaps: Gaps { outer: 0, inner: 0 },
    }
}

fn direction(s: &str) -> Direction {
    match s {
        "R" => Direction::Right,
        "L" => Direction::Left,
        "U" => Direction::Up,
        "D" => Direction::Down,
        other => panic!("no direction {other}"),
    }
}

/// Runs a space-separated script. Ends early at the edge of the tree.
fn run(t: &mut Tiling<W>, script: &str, frame: &Frame) -> Outcome {
    let mut words = script.split_whitespace();
    while let Some(word) = words.next() {
        let mut arg = || words.next().unwrap_or_else(|| panic!("{word} what?"));
        let outcome = match word {
            "Move" => t.move_focused(direction(arg())),
            "Focus" => t.focus_direction(direction(arg()), frame),
            "Press" => {
                t.modifiers_changed();
                Outcome::Handled
            }
            other => {
                match other {
                    "Map" => t.map(arg().chars().next().unwrap(), true, frame),
                    "Close" => t.remove(arg().chars().next().unwrap()),
                    "Out" => t.select_out(),
                    "In" => t.select_in(),
                    "Flip" => t.toggle_orientation(),
                    "Stack" => t.toggle_stack(frame),
                    "Outwards" => t.resize(direction(arg()), Grow::Outwards, 12, frame),
                    "InwardsEdge" => t.resize(direction(arg()), Grow::Inwards, 12, frame),
                    other => panic!("no action {other}"),
                }
                Outcome::Handled
            }
        };
        if outcome == Outcome::Edge {
            return Outcome::Edge;
        }
    }
    Outcome::Handled
}

type Case = (&'static str, &'static str, &'static str, &'static str);

/// Expecting `EDGE` alone means the tree is left as it was.
#[rustfmt::skip]
const CASES: &[Case] = &[
    ("P1", "(empty)", "Map n", "n*"),
    ("P2", "a*", "Map n", "row[a, n*]"),
    ("P3", "row[a, b*]", "Map n", "row[a, column[b, n*]]"),
    ("P4", "row[a, column[b, c*]]", "Map n", "row[a, column[b, row[c, n*]]]"),
    ("P6", "row[a:0.7, b*:0.3]", "Map n", "row[a:0.7, column[b:0.5, n:0.5]:0.3]"),
    ("P10", "row[a, stack[b*, c]]", "Map n", "row[a, stack[b, c, n*]]"),

    ("X1", "a", "Close a", "(empty)"),
    ("X2", "row[a, b]", "Close a", "b"),
    ("X3", "row[a:0.2, b:0.3, c:0.5]", "Close a", "row[b:0.375, c:0.625]"),
    ("X4", "row[x:0.4, column[a, b]:0.6]", "Close a", "row[x:0.4, b:0.6]"),
    ("X5", "row[x, column[a, row[b:0.3, c:0.7]]]", "Close a", "row[x, row[b:0.3, c:0.7]]"),
    ("X6", "column[row[a, b], c]", "Close c", "row[a, b]"),
    ("X7", "row[stack[a, +b, c], x]", "Close a", "row[stack[b, +c], x]"),
    ("X8", "row[stack[a, b, +c], x]", "Close c", "row[stack[a, +b], x]"),
    ("X9", "row[stack[+a, b], x]", "Close b", "row[stack[+a], x]"),
    ("X10", "row[stack[+a]:0.3, x:0.7]", "Close a", "x"),

    ("M0-1", "a*", "Move R", "EDGE"),
    ("M0-2", "a*", "Move U", "EDGE"),
    ("M1-1", "column[a*, b]", "Move R", "row[b, a*]"),
    ("M1-2", "column[a*, b]", "Move L", "row[a*, b]"),
    ("M1-3", "column[a*, b, c]", "Move R", "row[column[b, c], a*]"),
    ("M1-4", "row[a*, b]", "Move U", "column[a*, b]"),
    ("M1-5", "row[x:0.4, column[a*:0.25, b:0.75]:0.6]", "Move R", "row[x:0.4, row[b:0.5, a*:0.5]:0.6]"),
    ("M1-6", "row[x, column[a*, b]]", "Move L", "row[x, row[a*, b]]"),
    ("M1-7", "column[row[b, row[c, a*]], d]", "Move R", "column[row[b, c, a*], d]"),
    ("M1-8", "row[b, column[c, a*]]", "Move D", "column[row[b, c], a*]"),
    ("M2-1", "row[row[b, a*]:0.75, c:0.25]", "Move R", "row[b:1/3, a*:1/2, c:1/6]"),
    ("M2-2", "row[c:0.25, row[a*, b]:0.75]", "Move L", "row[c:1/6, a*:1/3, b:1/2]"),
    ("M2-3", "row[row[b, c, a*], d]", "Move R", "row[row[b, c], a*, d]"),
    ("M3-1", "row[a*, stack[+b, c]]", "Move R", "stack[a*, b, c]"),
    ("M3-2", "row[stack[b, +c], a*]", "Move L", "stack[b, c, a*]"),
    ("M3-3", "column[stack[+b], a*]", "Move U", "stack[b, a*]"),
    ("M3-4", "row[x:0.3, column[a*, stack[+b]]:0.7]", "Move D", "row[x:0.3, stack[b, a*]:0.7]"),
    ("M3-5", "row[a*, stack[+b], c]", "Move R", "row[row[a*, stack[+b]], c]"),
    ("M3-6", "row[stack[a*], stack[+b]]", "Move R", "row[stack[+b], stack[a*]]"),
    ("M3-7", "row[column[a, c]*, stack[+b]]", "Move R", "row[stack[+b], column[a, c]*]"),
    ("M4a-1", "row[a*, row[b, c]]", "Move R", "row[a*, b, c]"),
    ("M4a-2", "column[a*, column[b, c]]", "Move D", "column[a*, b, c]"),
    ("M4b-1", "row[row[b, c], a*]", "Move L", "row[b, c, a*]"),
    ("M4c-1", "row[a*, column[b, c]]", "Move R", "column[b, a*, c]"),
    ("M4c-2", "column[a*, row[b, c]]", "Move D", "row[b, a*, c]"),
    ("M4c-3", "row[a*, column[b:0.2, c:0.8]]", "Move R", "column[b:2/15, a*:1/3, c:8/15]"),
    ("M4c-4", "column[x:0.3, row[a*, column[b, c]]:0.7]", "Move R", "column[x:0.3, column[b, a*, c]:0.7]"),
    ("M4c-5", "row[column[a, b]*, column[c, d]]", "Move R", "column[c, column[a, b]*, d]"),
    ("M4d-1", "row[a*, column[b, c, d]]", "Move R", "column[b, row[a*, c], d]"),
    ("M4d-2", "row[column[b, c, d], a*]", "Move L", "column[b, row[c, a*], d]"),
    ("M4d-3", "column[a*, row[b, c, d]]", "Move D", "row[b, column[a*, c], d]"),
    ("M5-1", "row[a*:0.3, b:0.7]", "Move R", "row[b:0.7, a*:0.3]"),
    ("M5-2", "column[x, row[b, a*]]", "Move L", "column[x, row[a*, b]]"),
    ("M6-1", "row[a*, b, c]", "Move R", "row[row[a*, b]:0.5, c:0.5]"),
    ("M6-2", "row[a*:0.2, b:0.3, c:0.5]", "Move R", "row[row[a*:0.5, b:0.5]:0.375, c:0.625]"),
    ("M6-3", "row[a, b, c*]", "Move L", "row[a, row[b, c*]]"),
    ("M6-4", "row[a, b*, c]", "Move R", "row[a, row[b*, c]]"),
    ("M6-5", "row[a*, column[b, c], d]", "Move R", "row[row[a*, column[b, c]], d]"),
    ("M6-6", "row[a*, b, c]", "Move R Move R Move R", "row[b, a*, c]"),
    ("M7-1", "row[b, a*]", "Move R", "EDGE"),
    ("M7-2", "row[b, row[c, a*]]", "Move R", "row[b, c, a*]"),
    ("M7-3", "column[b, a*]", "Move D", "EDGE"),
    ("M7-4", "column[b, a*]", "Move R", "row[b, a*]"),
    ("M7-5", "row[b, a*]", "Move L", "row[a*, b]"),
    ("M7-6", "row[b, row[x, row[c, a*]]]", "Move R", "row[b, row[x, c, a*]]"),
    ("S1-1", "row[stack[a*, b, c], x]", "Move R", "row[stack[b, a*, c], x]"),
    ("S1-2", "row[stack[a, b*, c], x]", "Move L", "row[stack[b*, a, c], x]"),
    ("S2-1", "row[stack[a, b, c*], x]", "Move R", "row[row[stack[a, +b], c*], x]"),
    ("S2-2", "row[stack[a*, b], x]", "Move L", "row[row[a*, stack[+b]], x]"),
    ("S2-3", "row[stack[a, b*], x]", "Move U", "row[column[b*, stack[+a]], x]"),
    ("S2-4", "row[stack[a*, b, c], x]", "Move D", "row[column[stack[+b, c], a*], x]"),
    ("S3-1", "row[stack[a*], x]", "Move R", "row[x, stack[a*]]"),
    ("S3-2", "row[stack[a, b]*, x]", "Move R", "row[x, stack[a, b]*]"),

    ("F1", "row[a*, b]", "Focus R", "row[a, b*]"),
    ("F2", "row[a*, b]", "Focus L", "EDGE"),
    ("F3", "row[a*, b]", "Focus U", "EDGE"),
    ("F4", "row[a*, column[b, c]]", "Focus R", "row[a, column[b*, c]]"),
    ("F5", "row[a*, column[b, c, d]]", "Focus R", "row[a, column[b, c*, d]]"),
    ("F6", "row[column[b, c], a*]", "Focus L", "row[column[b*, c], a]"),
    ("F7", "column[row[x, a*], row[b, c]]", "Focus D", "column[row[x, a], row[b*, c]]"),
    ("F8", "column[row[b, c], row[x, a*]]", "Focus U", "column[row[b, c*], row[x, a]]"),
    ("F9", "column[a*, row[b, c]]", "Focus D", "column[a, row[b*, c]]"),
    ("F10", "row[a*, row[b, c]]", "Focus R", "row[a, row[b*, c]]"),
    ("F11", "row[row[b, c], a*]", "Focus L", "row[row[b, c*], a]"),
    ("F12", "row[a*, column[row[b, c], d]]", "Focus R", "row[a, column[row[b*, c], d]]"),
    ("F13", "column[row[x, a*], y]", "Focus R", "EDGE"),
    ("F14", "column[row[a*, x], y]", "Focus D", "column[row[a, x], y*]"),
    ("F15", "row[column[a, b]*, c]", "Focus R", "row[column[a, b], c*]"),
    ("F16", "row[stack[a*, b], c]", "Press Focus R", "row[stack[a, b*], c]"),
    ("F17", "row[stack[a*, b], c]", "Press Focus R Focus R", "row[stack[+a, b], c*]"),
    ("F18", "row[stack[a*, b], c]", "Press Focus R Press Press Focus R", "row[stack[a, +b], c*]"),
    ("F19", "row[stack[a, b*], c]", "Press Focus U", "EDGE"),

    ("O1", "row[a*:0.3, b:0.7]", "Flip", "column[a*:0.3, b:0.7]"),
    ("O2", "row[x, column[a*, b]]", "Flip", "row[x, row[a*, b]]"),
    ("O3", "a*", "Flip", "a*"),
    ("O4", "row[column[a, b]*, c]", "Flip", "column[column[a, b]*, c]"),
    ("O5", "row[x, column[a*, b]]", "Flip Flip", "row[x, column[a*, b]]"),

    ("R1", "row[a*:960, b:960]", "Outwards R", "row[a*:972, b:948]"),
    ("R2", "row[a*, b]", "InwardsEdge L", "row[a*, b]"),
    ("R3", "row[b:960, a*:960]", "InwardsEdge L", "row[b:972, a*:948]"),
    ("R4", "row[x:960, column[a*, b]:960]", "Outwards L", "row[x:948, column[a*, b]:972]"),
    ("R5", "row[x, column[a*:540, b:540]]", "Outwards D", "row[x, column[a*:552, b:528]]"),
    ("R6", "row[a*:1555, b:365]", "Outwards R", "row[a*:1560, b:360]"),
    ("R7", "row[a*, column[b, c]]", "Outwards U", "row[a*, column[b, c]]"),

    ("U1", "row[a, column[b*, c]]", "Out", "row[a, column[b, c]*]"),
    ("U2", "row[a, column[b*, c]]", "Out Out", "row[a, column[b, c]]*"),
    ("U3", "row[a, column[b*, c]]", "Out Out Out", "row[a, column[b, c]]*"),
    ("U4", "row[a, column[b*, c]]", "Out Out In", "row[a, column[b, c]*]"),
    ("U5", "row[a, column[b, c*]]", "Out Out In In", "row[a, column[b, c*]]"),
    ("U6", "row[a, column[b, c]]*", "In", "row[a*, column[b, c]]"),
    ("U7", "row[a, stack[b*, c]]", "Out", "row[a, stack[b, c]*]"),
    ("U8", "row[a, stack[b*, c]]", "Out Out", "row[a, stack[b, c]]*"),
    ("U9", "row[a, stack[b*, c]]", "Out Out In", "row[a, stack[b, c]*]"),
    ("U10", "row[a, stack[b*, c]]", "Out Out In In", "row[a, stack[b*, c]]"),
    ("U11", "a*", "In", "a*"),

    ("T1", "row[a*, b]", "Stack", "row[stack[a*], b]"),
    ("T2", "row[stack[a*], b]", "Stack", "row[a*, b]"),
    ("T3", "row[stack[a*, b, c], x]", "Stack", "row[column[a, column[b, c]]*, x]"),
    ("T4", "stack[a*, b, c]", "Stack", "row[a, column[b, c]]*"),
    ("T5", "stack[a*, b, c, d]", "Stack", "row[a, column[b, column[c, d]]]*"),
    ("T6", "row[column[a, stack[b, c]]*:0.4, x:0.6]", "Stack", "row[stack[a*, b, c]:0.4, x:0.6]"),
    ("T7", "row[column[a, b*], x]", "Out Stack", "row[stack[a*, b], x]"),

    ("W1-1", "row[a*:0.3, b:0.7]", "Swap Focus R", "row[b:0.3, a*:0.7]"),
    ("W1-2", "column[row[a*, b], c]", "Swap Focus D", "column[row[c, b], a*]"),
    ("W1-3", "row[a*, column[b, c]]", "Swap Focus R", "row[b, column[a*, c]]"),
    ("W1-4", "row[a*, b, c]", "Swap Focus R Focus R", "row[c, b, a*]"),
    ("W1-5", "row[column[a, b]*:0.6, c:0.4]", "Swap Focus R", "row[c:0.6, column[a, b]*:0.4]"),
    ("W3-1", "row[stack[a*, b], c]", "Swap Focus R", "row[stack[c, b], a*]"),
];

#[test]
fn scripted_cases() {
    for (id, before, script, after) in CASES {
        let mut t = parse(before, "");
        let outcome = match script.strip_prefix("Swap ") {
            Some(script) => {
                let swap = t.start_swap().unwrap();
                let outcome = script
                    .split_whitespace()
                    .filter(|word| *word != "Focus")
                    .map(|dir| t.focus_for_swap(&swap, direction(dir), &SCREEN))
                    .last()
                    .unwrap();
                t.commit_swap(swap);
                outcome
            }
            None => run(&mut t, script, &SCREEN),
        };
        if *after == "EDGE" {
            assert_eq!(outcome, Outcome::Edge, "{id}");
        } else {
            assert_eq!(outcome, Outcome::Handled, "{id}");
            assert_same(id, &t, after);
        }
    }
}

#[test]
fn placement_depends_on_the_output_and_on_history() {
    let square = frame(1000, 1000);
    let portrait = frame(1080, 1920);
    #[rustfmt::skip]
    let cases = [
        ("P5", "a*", "", &square, "column[a, n*]"),
        ("P7", "row[a, b]", "fba", &SCREEN, "row[a, column[b, n*]]"),
        ("P8", "row[a, b]", "", &SCREEN, "row[row[a, b], n*]"),
        ("P9", "row[a, b]", "", &portrait, "column[row[a, b], n*]"),
        ("P11", "row[a, stack[+b, c]]", "ab", &SCREEN, "row[column[a, n*], stack[+b, c]]"),
        ("P12", "row[a, column[b, c]]*", "c", &SCREEN, "row[a, column[b, row[c, n*]]]"),
    ];
    for (id, before, history, frame, after) in cases {
        let mut t = parse(before, history);
        t.map('n', true, frame);
        assert_same(id, &t, after);
    }
}

#[test]
fn arrivals_go_on_the_side_they_came_from() {
    #[rustfmt::skip]
    let cases = [
        ("P13", "row[x, y]", "n*", "R", "row[n*, row[x, y]]"),
        ("P14", "x", "n*", "L", "row[x, n*]"),
        ("P14", "x", "n*", "U", "column[x, n*]"),
        ("P14", "x", "n*", "D", "column[n*, x]"),
        ("A-1", "x", "a*", "R", "row[a*, x]"),
        ("A-2", "x", "a*", "L", "row[x, a*]"),
        ("A-3", "row[x, y]", "a*", "R", "row[a*, row[x, y]]"),
        ("A-4", "x", "column[a:0.3, b:0.7]*", "R", "row[column[a:0.3, b:0.7]*, x]"),
        ("A-5", "(empty)", "a*", "R", "a*"),
    ];
    for (id, there, coming, dir, after) in cases {
        let mut t = parse(there, "");
        let piece = parse(coming, "").detach_focused().unwrap();
        t.attach(piece, Arrival::Moving(direction(dir)), &SCREEN);
        assert_same(id, &t, after);
    }
}

#[test]
fn f19_resets_the_tab_on_the_way_out() {
    let mut t = parse("row[stack[a*, b], c]", "");
    assert_eq!(run(&mut t, "Press Focus R Focus U", &SCREEN), Outcome::Edge);
    assert_same("F19", &t, "row[stack[a*, b], c]");
}

#[test]
fn w_edge_focus_leaves_and_the_swap_does_nothing_here() {
    let mut t = parse("row[a*, b]", "");
    let swap = t.start_swap().unwrap();
    assert_eq!(run(&mut t, "Focus L", &SCREEN), Outcome::Edge);
    t.commit_swap(swap);
    assert_same("W-edge", &t, "row[a*, b]");
}

#[test]
fn r8_steps_add_up() {
    let mut t = parse("row[a*:960, b:960]", "");
    for px in [12, 14, 16, 18, 20] {
        t.resize(Direction::Right, Grow::Outwards, px, &SCREEN);
    }
    assert_same("R8", &t, "row[a*:1040, b:880]");
}

#[test]
fn dragged_splits() {
    use Direction::{Down, Left, Right};
    #[rustfmt::skip]
    let cases = [
        ("Rd1", "row[a:960, column[b, c]:960]", Left, -100, Some("row[a:860, column[b, c]:1060]")),
        ("Rd2", "row[a, column[b:540, c:540]]", Down, 60, Some("row[a, column[b:600, c:480]]")),
        ("Rd3", "row[a, column[b, c]]", Right, 50, None),
    ];
    for (id, before, edge, delta, after) in cases {
        let mut t = parse(before, "");
        let drag = t.start_split_drag('b', &[edge], &SCREEN);
        assert_eq!(drag.is_some(), after.is_some(), "{id}");
        if let (Some(drag), Some(after)) = (drag, after) {
            // Twice: the delta is a total, not a step.
            t.drag_split(&drag, delta / 2);
            t.drag_split(&drag, delta);
            assert_same(id, &t, after);
        }
    }
}

/// A point inside a node's rectangle in the drag layout.
fn over(t: &Tiling<W>, drag: &Drag<W>, key: Key<W>, fx: f64, fy: f64) -> Point {
    let r = drag.preview(t, SCREEN.area).layout.get(key).unwrap();
    Point {
        x: r.x + (f64::from(r.w) * fx) as i32,
        y: r.y + (f64::from(r.h) * fy) as i32,
    }
}

fn settle(t: &mut Tiling<W>, drag: &mut Drag<W>, p: Point) {
    drag.motion(t, SCREEN.area, p, 1_000);
    drag.motion(t, SCREEN.area, p, 2_000);
}

#[test]
fn drops_from_another_screen() {
    enum At {
        Over(W, f64, f64),
        Px(i32, i32),
    }
    use At::{Over, Px};
    #[rustfmt::skip]
    let cases = [
        ("Z1", "row[a, b]", Over('b', 0.5, 0.5), "row[a, stack[b, x*]]"),
        ("Z2", "row[a, stack[+b, c]]", Over('b', 0.5, 0.5), "row[a, stack[b, c, x*]]"),
        ("Z3", "row[a, b]", Over('b', 0.9, 0.5), "row[a, row[b, x*]]"),
        ("Z4", "row[a, b]", Over('b', 0.5, 0.1), "row[a, column[x*, b]]"),
        ("Z5", "y", Px(100, 80), "row[x*, y]"),
        ("Z6", "y", Px(480, 270), "column[x*, y]"),
        ("Z7", "row[a:0.6, b:0.4]", Px(1910, 540), "row[a:0.4, b:4/15, x*:1/3]"),
        ("Z8", "row[a:0.6, b:0.4]", Px(10, 540), "row[x*:1/3, a:0.4, b:4/15]"),
        ("Z9", "row[a, b]", Px(960, 10), "column[x*, row[a, b]]"),
        ("Z10", "row[a, b]", Px(5, 5), "row[x*, a, b]"),
        ("Z10", "row[a, b]", Px(1915, 5), "column[x*, row[a, b]]"),
        ("Z10", "row[a, b]", Px(1915, 1075), "row[a, b, x*]"),
        ("Z10", "row[a, b]", Px(5, 1075), "row[x*, a, b]"),
        ("Z11", "row[a, b, c]", Px(32 + 1856 * 2 / 3, 540), "row[a, b, x*, c]"),
        ("Z12", "row[a, column[b, c]]", Px(1904, 540), "row[a, column[b, c], x*]"),
        ("Z13", "row[a, column[b, c]]", Px(1872, 540), "row[a, row[column[b, c], x*]]"),
        ("Z14", "row[a, column[b, c]]", Px(1400, 48), "row[a, column[x*, b, c]]"),
        ("Z15", "row[a, column[b, c]]", Px(960, 540), "row[a, x*, column[b, c]]"),
        ("Z17", "(empty)", Px(500, 500), "x*"),
    ];
    for (id, there, at, after) in cases {
        let mut t = parse(there, "");
        let mut drag = Drag::carrying('x');
        let p = match at {
            Px(x, y) => Point { x, y },
            Over(w, fx, fy) => {
                let key = match t.stack_of(w) {
                    Some(s) => Key::Stack(s.id()),
                    None => Key::Window(w),
                };
                over(&t, &drag, key, fx, fy)
            }
        };
        settle(&mut t, &mut drag, p);
        drag.finish(&mut t, &SCREEN);
        assert_same(id, &t, after);
    }
}

#[test]
fn z16_dropping_on_the_own_slot_changes_nothing() {
    let mut t = parse("row[a:0.3, x*:0.7]", "");
    let mut drag = Drag::start(&t, 'x').unwrap();
    let p = over(&t, &drag, Key::Window('x'), 0.5, 0.5);
    settle(&mut t, &mut drag, p);
    assert!(drag.is_in_slot());
    drag.finish(&mut t, &SCREEN);
    assert_same("Z16", &t, "row[a:0.3, x*:0.7]");
}

#[test]
fn z18_the_slot_closes_once_it_is_left() {
    let mut t = parse("row[a, x*, b]", "");
    let mut drag = Drag::start(&t, 'x').unwrap();
    let p = over(&t, &drag, Key::Window('a'), 0.5, 0.5);
    drag.motion(&mut t, SCREEN.area, p, 1_000);
    drag.motion(&mut t, SCREEN.area, p, 1_400);
    assert!(drag.is_in_slot(), "500 ms to leave the own slot");
    drag.motion(&mut t, SCREEN.area, p, 1_500);
    assert!(!drag.is_in_slot());
    assert_same("Z18", &t, "row[a, b]");
    drag.finish(&mut t, &SCREEN);
    assert_same("Z18", &t, "row[stack[a, x*], b]");
}

#[test]
fn tabs_dragged_out() {
    let mut t = parse("row[a, stack[b, c*]]", "");
    let stack = Key::Stack(t.stack_of('c').unwrap().id());
    let mut drag = Drag::start_tab(&mut t, 'c').unwrap();
    assert_same("Z19", &t, "row[a, stack[+b]]");
    let p = over(&t, &drag, stack, 0.5, 0.5);
    settle(&mut t, &mut drag, p);
    drag.finish(&mut t, &SCREEN);
    assert_same("Z19", &t, "row[a, stack[b, c*]]");

    let mut drag = Drag::start_tab(&mut t, 'c').unwrap();
    let p = over(&t, &drag, Key::Window('a'), 0.1, 0.5);
    settle(&mut t, &mut drag, p);
    drag.finish(&mut t, &SCREEN);
    assert_same("Z20", &t, "row[row[c*, a], stack[+b]]");
}

#[test]
fn z21_a_zone_that_vanished_places_afresh() {
    let mut t = parse("row[a*, b]", "");
    let mut drag = Drag::carrying('x');
    let p = over(&t, &drag, Key::Window('b'), 0.5, 0.5);
    settle(&mut t, &mut drag, p);
    t.remove('b');
    drag.finish(&mut t, &SCREEN);
    assert_same("Z21", &t, "row[a, x*]");
}

#[test]
fn z22_a_zone_needs_a_moment() {
    let mut t = parse("row[a, b]", "");
    let mut drag = Drag::carrying('x');
    let p = over(&t, &drag, Key::Window('b'), 0.5, 0.5);
    settle(&mut t, &mut drag, p);
    let p = over(&t, &drag, Key::Window('a'), 0.5, 0.5);
    drag.motion(&mut t, SCREEN.area, p, 3_000);
    drag.motion(&mut t, SCREEN.area, p, 3_149);
    drag.finish(&mut t, &SCREEN);
    assert_same("Z22", &t, "row[a, stack[b, x*]]");
}

#[test]
fn a_split_target_makes_room_and_holds_still() {
    let mut t = parse("row[a, b]", "");
    let mut drag = Drag::carrying('x');
    let p = over(&t, &drag, Key::Window('b'), 0.9, 0.5);
    settle(&mut t, &mut drag, p);
    let zone = drag.zone();
    let preview = drag.preview(&t, SCREEN.area);
    assert_eq!(preview.hint, preview.layout.get(Key::Window('x')));
    assert!(preview.hint.unwrap().contains(p));
    // Now over its own placeholder. That must not count as a new target.
    settle(&mut t, &mut drag, Point { x: p.x + 2, y: p.y });
    assert_eq!(drag.zone(), zone);
}

#[test]
fn gaps_are_halved_between_neighbours() {
    let t = parse("row[a, column[b, c]]", "");
    let layout = t.layout(&Frame {
        gaps: Gaps { outer: 4, inner: 8 },
        ..SCREEN
    });
    // Outer 4 all round, 8 at the edges, 4 each side of a split.
    assert_eq!(
        layout.get(Key::Window('a')),
        Some(Rect::new(12, 12, 944, 1056))
    );
    assert_eq!(
        layout.get(Key::Window('b')),
        Some(Rect::new(964, 12, 944, 524))
    );
    assert_eq!(
        layout.get(Key::Window('c')),
        Some(Rect::new(964, 544, 944, 524))
    );
}

/// Every id in the document is either a case here or listed as out of scope.
#[test]
fn no_rule_is_forgotten() {
    // §12 is about floating windows, which are not in the tree.
    const NOT_OURS: &[&str] = &["FL1", "FL2", "FL3", "FL4", "FL5"];
    let here = include_str!("main.rs");
    let ids: BTreeSet<&str> = RULES
        .split("```")
        .skip(1)
        .step_by(2)
        .skip(1) // the notation
        .flat_map(str::lines)
        .filter(|l| !l.starts_with(' '))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|w| w.chars().any(|c| c.is_ascii_digit()) || *w == "W-edge")
        .collect();
    assert!(ids.len() > 150, "only found {}", ids.len());
    let missing: Vec<_> = ids
        .iter()
        .filter(|id| !NOT_OURS.contains(id) && !here.contains(&format!("\"{id}\"")))
        .collect();
    assert!(missing.is_empty(), "no test for {missing:?}");
}

/// Hammers the tree with random actions and checks what must always hold.
#[test]
fn nothing_gets_lost() {
    let mut seed = 0x9e37_79b9_u64;
    let mut random = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let names: Vec<W> = ('a'..='j').collect();
    let mut t = Tiling::new();
    let mut other = Tiling::new();
    for step in 0..200_000 {
        let dir = Direction::ALL[random(4) as usize];
        let w = names[random(10) as usize];
        match random(13) {
            0 | 1 if !t.contains(w) && !other.contains(w) => t.map(w, true, &SCREEN),
            2 if random(3) == 0 => t.remove(w),
            3 | 4 => {
                if t.move_focused(dir) == Outcome::Edge
                    && let Some(piece) = t.detach_focused()
                {
                    other.attach(piece, Arrival::Moving(dir), &SCREEN);
                    std::mem::swap(&mut t, &mut other);
                }
            }
            5 => drop(t.focus_direction(dir, &SCREEN)),
            6 => t.select_out(),
            7 => t.select_in(),
            8 if random(3) == 0 => t.toggle_stack(&SCREEN),
            9 => t.toggle_orientation(),
            10 => t.resize(dir, Grow::Outwards, 12, &SCREEN),
            11 => {
                if let Some(swap) = t.start_swap() {
                    let _ = t.focus_for_swap(&swap, dir, &SCREEN);
                    t.commit_swap(swap);
                }
            }
            12 => {
                let mut there = t.windows();
                there.sort_unstable();
                if let Some(mut drag) = Drag::start(&t, w) {
                    let p = Point {
                        x: random(1920) as i32,
                        y: random(1080) as i32,
                    };
                    settle(&mut t, &mut drag, p);
                    settle(&mut t, &mut drag, Point { x: p.y, y: p.x / 2 });
                    drag.finish(&mut t, &SCREEN);
                    let mut after = t.windows();
                    after.sort_unstable();
                    assert_eq!(there, after, "step {step}: a drag changed who is here");
                }
            }
            _ => t.modifiers_changed(),
        }
        for t in [&t, &other] {
            let mut windows = t.windows();
            let count = windows.len();
            windows.sort_unstable();
            windows.dedup();
            assert_eq!(windows.len(), count, "step {step}: a window twice");
            assert_eq!(t.focus().is_none(), t.is_empty(), "step {step}");
            if let Some(Focus::Window(w)) = t.focus() {
                assert!(t.contains(*w), "step {step}: focus on a ghost");
                if let Some(s) = t.stack_of(*w) {
                    assert_eq!(s.active(), *w, "step {step}: focus on a hidden tab");
                }
            }
            assert!(
                t.is_empty() || !t.selected_windows().is_empty(),
                "step {step}"
            );
            for (_, r) in t.layout(&SCREEN).iter() {
                assert!(r.x >= 0 && r.right() <= 1920 && r.y >= 0 && r.bottom() <= 1080);
            }
        }
    }
}

#[test]
fn a_detached_window_knows_itself() {
    assert_eq!(Detached::window('a').front(), Some('a'));
}
