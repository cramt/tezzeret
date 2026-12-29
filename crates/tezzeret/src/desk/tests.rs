use super::*;

const A: WindowId = WindowId(1);
const B: WindowId = WindowId(2);
const C: WindowId = WindowId(3);
const LEFT: MonitorId = MonitorId(1);
const RIGHT: MonitorId = MonitorId(2);

fn desk() -> Desk {
    let mut desk = Desk::new(Settings {
        gaps: Gaps::default(),
        border: 0,
        workspace_axis: Axis::Column,
    });
    let left = Rect::new(0, 0, 1920, 1080);
    let right = Rect::new(1920, 0, 1920, 1080);
    desk.set_monitor(LEFT, left, left);
    desk.set_monitor(RIGHT, right, right);
    desk
}

fn press(desk: &mut Desk, actions: &[&str]) {
    for a in actions {
        assert_eq!(desk.pressed(&a.parse().unwrap()), None, "{a}");
    }
}

fn rect(desk: &Desk, w: WindowId) -> Option<Rect> {
    desk.scene()
        .windows
        .iter()
        .find(|p| p.id == w)
        .map(|p| match p.show {
            Show::Tiled { rect, .. }
            | Show::Preview { rect, .. }
            | Show::Carried { rect }
            | Show::Floating { rect }
            | Show::Maximized { rect } => rect,
            Show::Unsized | Show::Fullscreen { .. } => Rect::default(),
        })
}

fn workspace(desk: &Desk) -> (usize, usize) {
    (desk.current, desk.monitors[desk.current].active)
}

#[test]
fn windows_cross_to_the_side_they_came_from() {
    let mut d = desk();
    d.focus_monitor_at(Point { x: 2000, y: 5 });
    d.open(B, Hints::default());
    d.open(C, Hints::default());
    d.focus_monitor_at(Point { x: 5, y: 5 });
    d.open(A, Hints::default());
    press(&mut d, &["move right"]);
    // Beside everything over there, not in line with it.
    assert_eq!(rect(&d, A), Some(Rect::new(1920, 0, 960, 1080)));
    assert_eq!(rect(&d, B), Some(Rect::new(2880, 0, 480, 1080)));
    assert_eq!(d.focused(), Some(A));
    press(&mut d, &["move left"]);
    assert_eq!(rect(&d, A), Some(Rect::new(0, 0, 1920, 1080)));
}

#[test]
fn up_and_down_leave_for_another_workspace() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    // Side by side first goes above, and only then out.
    press(&mut d, &["move down"]);
    assert_eq!(rect(&d, B), Some(Rect::new(0, 540, 1920, 540)));
    press(&mut d, &["move down"]);
    assert_eq!(workspace(&d), (0, 1));
    assert_eq!((rect(&d, A), d.focused()), (None, Some(B)));
    assert_eq!(d.monitors[0].workspaces.len(), 3);
    // Alone, with only the empty one below: nowhere to go.
    press(&mut d, &["move down"]);
    assert_eq!(workspace(&d), (0, 1));
    press(&mut d, &["focus up"]);
    assert_eq!(d.focused(), Some(A));
}

#[test]
fn emptied_workspaces_disappear() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["move-to-workspace 2"]);
    assert_eq!(d.monitors[0].workspaces.len(), 3);
    press(&mut d, &["workspace 1"]);
    d.closed(A);
    press(&mut d, &["workspace 2"]);
    assert_eq!(workspace(&d), (0, 0));
    assert_eq!(d.focused(), Some(B));
    assert_eq!(d.monitors[0].workspaces.len(), 2);
}

#[test]
fn passing_through_workspaces_is_undone_when_the_monitor_changes() {
    let mut d = desk();
    let below = Rect::new(0, 1080, 1920, 1080);
    d.set_monitor(MonitorId(3), below, below);
    d.open(A, Hints::default());
    press(&mut d, &["focus down"]);
    assert_eq!(workspace(&d), (0, 1));
    press(&mut d, &["focus down"]);
    assert_eq!(d.current, 2);
    assert_eq!(d.monitors[0].active, 0);
}

#[test]
fn swap_happens_on_release() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["swap", "focus left"]);
    assert_eq!(rect(&d, A), Some(Rect::new(0, 0, 960, 1080)));
    assert_eq!(d.scene().hint, Some(Rect::new(0, 0, 960, 1080)));
    d.modifiers_changed(false);
    assert_eq!(rect(&d, B), Some(Rect::new(0, 0, 960, 1080)));
    assert_eq!(d.scene().hint, None);
    assert_eq!(d.focused(), Some(B));
}

#[test]
fn resizing_speeds_up_while_held() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["resize outwards", "focus left"]);
    assert!(d.wants_repeat());
    d.repeat();
    assert_eq!(rect(&d, B), Some(Rect::new(934, 0, 986, 1080)));
    d.released(&Action::Focus(Direction::Left));
    assert!(!d.wants_repeat());
    // Inwards, the arrow is the way the edge goes.
    press(&mut d, &["resize inwards", "move right"]);
    assert_eq!(rect(&d, B), Some(Rect::new(946, 0, 974, 1080)));
    d.released(&Action::Resize(Grow::Inwards));
    press(&mut d, &["focus left"]);
    assert_eq!(d.focused(), Some(A));
}

#[test]
fn drag_across_monitors() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    d.start_move(B, Point { x: 1400, y: 500 });
    assert!(d.uses_pointer());
    let there = Point { x: 2800, y: 500 };
    d.pointer_moved(there, 0);
    // Left its monitor: A gets the room at once.
    assert_eq!(rect(&d, A), Some(Rect::new(0, 0, 1920, 1080)));
    assert_eq!(
        d.scene().hint,
        Some(Rect::new(1920, 0, 1920, 1080)),
        "an empty monitor is one big target"
    );
    d.finish_pointer();
    assert!(!d.uses_pointer());
    assert_eq!(rect(&d, B), Some(Rect::new(1920, 0, 1920, 1080)));
}

#[test]
fn a_dragged_window_can_close() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    d.start_move(B, Point { x: 1400, y: 500 });
    d.pointer_moved(Point { x: 2800, y: 500 }, 0);
    d.closed(B);
    assert!(!d.uses_pointer());
    assert_eq!(d.scene().windows.len(), 1);
}

#[test]
fn unplugging_everything_keeps_the_windows() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.remove_monitor(LEFT);
    press(&mut d, &["workspace 1"]);
    assert_eq!(d.focused(), Some(A));
    d.remove_monitor(RIGHT);
    assert_eq!(d.scene(), Scene::default());
    d.open(B, Hints::default());
    let r = Rect::new(0, 0, 800, 600);
    d.set_monitor(MonitorId(9), r, r);
    assert_eq!(d.scene().windows.len(), 2);
}

#[test]
fn dialogs_float_in_the_middle() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(
        B,
        Hints {
            parent: Some(A),
            ..Hints::default()
        },
    );
    assert_eq!(d.scene().windows.last().unwrap().show, Show::Unsized);
    d.sized(B, (400, 200));
    assert_eq!(rect(&d, B), Some(Rect::new(760, 440, 400, 200)));
    assert_eq!(rect(&d, A), Some(Rect::new(0, 0, 1920, 1080)));
    assert_eq!(d.focused(), Some(B));
}

#[test]
fn floating_and_tiling_and_back() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["toggle-floating"]);
    assert_eq!(rect(&d, A), Some(Rect::new(0, 0, 1920, 1080)));
    press(&mut d, &["toggle-floating"]);
    assert_eq!(rect(&d, B), Some(Rect::new(960, 0, 960, 1080)));
    press(&mut d, &["toggle-tiling"]);
    d.open(C, Hints::default());
    assert_eq!(d.scene().windows.last().unwrap().show, Show::Unsized);
    press(&mut d, &["toggle-tiling"]);
    assert!(d.monitors[0].active().floating.is_empty());
}

/// FL1 to FL5 of the rules.
#[test]
fn arrows_between_floating_windows() {
    let float = |id, x, y| Floating {
        id,
        place: FloatPlace::At(Rect::new(x, y, 10, 10)),
    };
    let to = |list: &[Floating], dir| floating_towards(list, dir);
    let right = Direction::Right;
    assert_eq!(
        to(
            &[float(B, 500, 0), float(C, 300, 0), float(A, 100, 0)],
            right
        ),
        Some(C)
    );
    assert_eq!(to(&[float(B, 120, 800), float(A, 100, 0)], right), Some(B));
    assert_eq!(
        to(&[float(B, 100, 0), float(A, 100, 0)], Direction::Left),
        Some(B)
    );
    assert_eq!(to(&[float(A, 100, 0)], right), None);
}

#[test]
fn fullscreen_covers_and_uncovers() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["fullscreen"]);
    let shown = d.scene().windows;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].show, Show::Fullscreen { monitor: LEFT });
    // Something opening doesn't end it or take the keyboard.
    d.open(C, Hints::default());
    assert_eq!(d.focused(), Some(B));
    press(&mut d, &["fullscreen"]);
    assert_eq!(d.scene().windows.len(), 3);
    press(&mut d, &["maximize"]);
    d.open(WindowId(9), Hints::default());
    assert_eq!(d.scene().windows.len(), 4);
}

fn shown(desk: &Desk) -> Vec<(MonitorId, u32, bool)> {
    desk.workspaces()
        .iter()
        .map(|w| (w.monitor, w.index, w.active))
        .collect()
}

#[test]
fn panels_see_the_workspaces_and_can_pick_one() {
    let mut d = desk();
    assert_eq!(shown(&d), [(LEFT, 0, true), (RIGHT, 0, true)]);
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["move-to-workspace 2"]);
    let all = [
        (LEFT, 0, false),
        (LEFT, 1, true),
        (LEFT, 2, false),
        (RIGHT, 0, true),
    ];
    assert_eq!(shown(&d), all);

    let first = d.workspaces()[0].id;
    press(&mut d, &["output right"]);
    d.activate_workspace(first);
    assert_eq!((workspace(&d), d.focused()), ((0, 0), Some(A)));

    // Closing A leaves its workspace for good, and B's moves up a place but
    // is still the same one.
    let second = d.workspaces()[1].id;
    d.closed(A);
    d.activate_workspace(second);
    assert_eq!(d.workspaces()[0].id, second);
    assert_eq!(shown(&d)[0], (LEFT, 0, true));
}

#[test]
fn the_pointer_cant_reach_a_workspace_that_was_left() {
    let mut d = desk();
    d.open(A, Hints::default());
    d.open(B, Hints::default());
    press(&mut d, &["move down", "move down", "focus up"]);
    assert_eq!((workspace(&d), d.focused()), ((0, 0), Some(A)));
    // B is still drawn while its workspace slides away.
    d.focus(B);
    d.start_move(B, Point { x: 5, y: 5 });
    d.start_resize(B, Point { x: 5, y: 5 }, None);
    d.start_tab_drag(B, Point { x: 5, y: 5 });
    assert_eq!(workspace(&d), (0, 0));
    assert_eq!(d.focused(), Some(A));
    assert!(matches!(d.mode, Mode::Normal));
}
