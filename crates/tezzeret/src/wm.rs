//! The side facing river: collects what happened, lets the [`Desk`] decide in
//! the manage sequence, and applies its scene in the render sequence.

use std::{
    collections::HashMap,
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use cosmic_tree::{Direction, Point, Rect};
use tracing::{debug, info, warn};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::{
        wl_buffer,
        wl_compositor::WlCompositor,
        wl_pointer, wl_registry, wl_seat,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::{self, WlSurface},
    },
};
use wayland_protocols::wp::{
    cursor_shape::v1::client::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

use crate::{
    action::Action,
    anim::{Aim, Slide, Tweens},
    config::Config,
    desk::{
        CoverKind, Desk, Effect, Hints, MonitorId, Outline, Placed, Scene, Show, TabBar, WindowId,
        WorkspaceId,
    },
    input::InputSettings,
    paint::{Bar, Painter},
    river::{
        river_decoration_v1::RiverDecorationV1,
        river_input_manager_v1::RiverInputManagerV1,
        river_layer_shell_output_v1::{self, RiverLayerShellOutputV1},
        river_layer_shell_seat_v1::{self, RiverLayerShellSeatV1},
        river_layer_shell_v1::RiverLayerShellV1,
        river_libinput_config_v1::RiverLibinputConfigV1,
        river_node_v1::RiverNodeV1,
        river_output_v1::{self, RiverOutputV1},
        river_pointer_binding_v1::{self, RiverPointerBindingV1},
        river_seat_v1::{self, Modifiers, RiverSeatV1},
        river_shell_surface_v1::RiverShellSurfaceV1,
        river_window_manager_v1::{self, RiverWindowManagerV1},
        river_window_v1::{self, Capabilities, Edges, RiverWindowV1},
        river_xkb_binding_v1::{self, RiverXkbBindingV1},
        river_xkb_bindings_seat_v1::{self, RiverXkbBindingsSeatV1},
        river_xkb_bindings_v1::RiverXkbBindingsV1,
    },
    tap::SuperTap,
    workspaces::Workspaces,
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const REPEAT_DELAY: Duration = Duration::from_millis(300);
const REPEAT_EVERY: Duration = Duration::from_millis(33);
/// How far a pressed tab has to be pulled before it comes out of its bar.
const TAB_PULL: f64 = 8.0;
/// How often a sliding window moves: once a refresh at 240 Hz.
const FRAME: Duration = Duration::from_micros(4_167);

/// What [`App::manage`] has to get through, in the order it happened.
#[derive(Debug)]
enum Input {
    Pressed(Action),
    Released(Action),
    Super(bool),
    /// Shift, Ctrl or Alt went down or up.
    OtherModifier,
    /// A key that isn't a modifier, bound or not.
    Typed,
    Repeat,
    Clicked(WindowId),
    Hovered(WindowId),
    Grab(PointerVerb),
    /// An app's own title bar or edges.
    MoveRequested(WindowId),
    ResizeRequested(WindowId, Edges),
    CoverRequested(WindowId, CoverKind, bool),
    Dragged {
        dx: i32,
        dy: i32,
    },
    ButtonsUp,
    TabClicked(WindowId),
    TabClosed(WindowId),
    TabPulled(WindowId, Point),
    WorkspaceClicked(WorkspaceId),
}

/// What a key does, and whether it does it on a locked screen.
pub struct Bound {
    action: Action,
    when_locked: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum PointerVerb {
    Move,
    Resize,
}

/// River's side of a window, and what it was last told.
struct Window {
    proxy: RiverWindowV1,
    node: RiverNodeV1,
    title: String,
    app_id: String,
    parent: Option<RiverWindowV1>,
    min: (i32, i32),
    max: (i32, i32),
    size: (i32, i32),
    /// The desk doesn't know about it yet.
    is_new: bool,
    closed: bool,
    told: Told,
    tabs: Option<TabSurface>,
}

#[derive(Default)]
struct Told {
    size: Option<(i32, i32)>,
    fullscreen: Option<MonitorId>,
    maximized: bool,
    tiled: Option<bool>,
}

struct TabSurface {
    surface: WlSurface,
    decoration: RiverDecorationV1,
    painted: Option<Bar>,
    scale: i32,
}

impl TabSurface {
    fn destroy(self) {
        self.decoration.destroy();
        self.surface.destroy();
    }
}

struct Output {
    id: MonitorId,
    proxy: RiverOutputV1,
    layers: Option<RiverLayerShellOutputV1>,
    position: Option<(i32, i32)>,
    size: Option<(i32, i32)>,
    area: Option<Rect>,
    removed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerFocus {
    None,
    /// A panel has the keyboard, until something else is focused.
    Lent,
    /// A panel has the keyboard, and keeps it.
    Taken,
}

struct Seat {
    proxy: RiverSeatV1,
    keys: RiverXkbBindingsSeatV1,
    bindings: Vec<RiverXkbBindingV1>,
    pointer_bindings: Vec<RiverPointerBindingV1>,
    _layers: Option<RiverLayerShellSeatV1>,
    is_new: bool,
    pointer: Point,
    /// Where it was at the end of the last manage sequence.
    pointer_before: Point,
    hovered: Option<WindowId>,
    /// Where the running pointer operation began.
    operation: Option<Point>,
    layer_focus: LayerFocus,
    /// What river was last told. The outer `None` means nothing yet.
    told_focus: Option<Option<WindowId>>,
}

/// The translucent rectangle for drop targets.
struct Highlight {
    surface: WlSurface,
    viewport: WpViewport,
    shell_surface: RiverShellSurfaceV1,
    node: RiverNodeV1,
    shown: Option<Rect>,
}

/// The pointer over one of our own tab bars.
#[derive(Default)]
struct OverTabs {
    window: Option<WindowId>,
    x: f64,
    y: f64,
    /// The tab the left button went down on, and where.
    pressed: Option<(WindowId, f64, f64)>,
}

#[derive(Default)]
struct Globals {
    wm: Option<RiverWindowManagerV1>,
    keys: Option<RiverXkbBindingsV1>,
    layers: Option<RiverLayerShellV1>,
    compositor: Option<WlCompositor>,
    shm: Option<WlShm>,
    viewporter: Option<WpViewporter>,
    pixels: Option<WpSinglePixelBufferManagerV1>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
}

pub struct App {
    config: Config,
    desk: Desk,
    painter: Painter,
    globals: Globals,
    windows: HashMap<WindowId, Window>,
    outputs: Vec<Output>,
    seat: Option<Seat>,
    highlight: Option<Highlight>,
    over_tabs: OverTabs,
    wl_pointer: Option<(wl_pointer::WlPointer, Option<WpCursorShapeDeviceV1>)>,
    inputs: Vec<Input>,
    workspaces: Option<Workspaces>,
    locked: bool,
    super_tap: SuperTap,
    /// Bottom to top, as river last heard it.
    order: Vec<WindowId>,
    /// Only for logging what changed.
    last_scene: Scene,
    next_id: u32,
    started: Instant,
    next_repeat: Option<Instant>,
    tweens: Tweens,
    /// Monitors switching workspace.
    slides: HashMap<MonitorId, Slide>,
    /// What each monitor showed at the last manage sequence, and where.
    shown_workspace: HashMap<MonitorId, (WorkspaceId, u32)>,
    /// Where each window was last drawn, for sliding it away.
    drawn: HashMap<WindowId, Rect>,
    next_frame: Option<Instant>,
    pub done: bool,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self {
            desk: Desk::new(config.settings),
            tweens: Tweens::new(config.animation),
            painter: Painter::new(config.theme.clone()),
            config,
            globals: Globals::default(),
            windows: HashMap::new(),
            outputs: Vec::new(),
            seat: None,
            highlight: None,
            over_tabs: OverTabs::default(),
            wl_pointer: None,
            inputs: Vec::new(),
            workspaces: None,
            locked: false,
            super_tap: SuperTap::default(),
            order: Vec::new(),
            last_scene: Scene::default(),
            next_id: 0,
            started: Instant::now(),
            next_repeat: None,
            slides: HashMap::new(),
            shown_workspace: HashMap::new(),
            drawn: HashMap::new(),
            next_frame: None,
            done: false,
        }
    }

    /// Says what is missing if river (the right river) isn't there.
    pub fn check_globals(&self) -> anyhow::Result<()> {
        let g = &self.globals;
        for (there, name) in [
            (g.wm.is_some(), "river_window_manager_v1"),
            (g.keys.is_some(), "river_xkb_bindings_v1"),
            (g.compositor.is_some(), "wl_compositor"),
            (g.shm.is_some(), "wl_shm"),
            (g.viewporter.is_some(), "wp_viewporter"),
            (g.pixels.is_some(), "wp_single_pixel_buffer_manager_v1"),
        ] {
            anyhow::ensure!(there, "no {name}: this needs river 0.5 or newer");
        }
        Ok(())
    }

    pub fn run_startup(&self) {
        for command in &self.config.startup {
            spawn(command);
        }
    }

    fn id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    fn window_of(&self, proxy: &RiverWindowV1) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|(_, w)| w.proxy == *proxy)
            .map(|(id, _)| *id)
    }

    /// Asks river for a manage sequence, for input it doesn't know about.
    fn nudge(&self) {
        if let Some(wm) = &self.globals.wm {
            wm.manage_dirty();
        }
    }

    /// How long the main loop may sleep.
    pub fn timeout(&self) -> Option<Duration> {
        [self.next_repeat, self.next_frame]
            .into_iter()
            .flatten()
            .min()
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub fn tick(&mut self) {
        if self.next_repeat.is_some_and(|at| at <= Instant::now()) {
            self.next_repeat = Some(Instant::now() + REPEAT_EVERY);
            self.inputs.push(Input::Repeat);
            self.nudge();
        }
        // The manage sequence asked for sets up the next one.
        if self
            .next_frame
            .take_if(|at| *at <= Instant::now())
            .is_some()
        {
            self.nudge();
        }
    }

    // Manage: decisions, sizes and focus

    fn manage(&mut self, qh: &QueueHandle<Self>) {
        self.sync_outputs();
        self.close_windows();
        self.open_windows();
        self.set_up_seat();

        let focus_before = self.desk.focus_rect();
        let mut by_key = false;
        for input in std::mem::take(&mut self.inputs) {
            by_key |= matches!(input, Input::Pressed(_));
            self.handle(input);
        }
        self.hover_empty_monitor();
        self.next_repeat = match (self.desk.wants_repeat(), self.next_repeat) {
            (true, None) => Some(Instant::now() + REPEAT_DELAY),
            (true, at) => at,
            (false, _) => None,
        };

        let scene = self.desk.scene();
        let now = Instant::now();
        let jump = self.desk.uses_pointer();
        self.tweens.aim(
            scene.windows.iter().filter_map(|p| {
                let (rect, jump) = match &p.show {
                    Show::Tiled { rect, .. }
                    | Show::Preview { rect, .. }
                    | Show::Floating { rect }
                    | Show::Maximized { rect } => (*rect, jump),
                    Show::Carried { rect } => (*rect, true),
                    Show::Fullscreen { .. } | Show::Unsized => return None,
                };
                Some(Aim {
                    id: p.id,
                    rect,
                    jump,
                })
            }),
            now,
        );
        if self.last_scene != scene {
            debug!(
                "scene: {}",
                scene.describe(|id| match self.windows.get(&id) {
                    Some(w) => w.title.clone(),
                    None => "?".into(),
                })
            );
            self.last_scene = scene.clone();
        }
        self.start_slides(&scene, now);
        self.manage_windows(&scene, now);
        self.next_frame =
            (self.tweens.any_moving(now) || !self.slides.is_empty()).then(|| now + FRAME);
        self.manage_seat(&scene, by_key, focus_before);
        self.manage_workspaces(qh);
        if let Some(wm) = &self.globals.wm {
            wm.manage_finish();
        }
    }

    fn start_slides(&mut self, scene: &Scene, now: Instant) {
        self.slides.retain(|_, s| !s.is_done(now));
        let length = self.config.animation;
        let axis = self.config.settings.workspace_axis;
        for info in self.desk.workspaces().into_iter().filter(|w| w.active) {
            let was = self
                .shown_workspace
                .insert(info.monitor, (info.id, info.index));
            let Some((was, was_index)) = was else {
                continue;
            };
            if was == info.id || length.is_zero() {
                continue;
            }
            let monitor = self
                .outputs
                .iter()
                .find(|o| o.id == info.monitor)
                .and_then(|o| {
                    Some(Rect::new(
                        o.position?.0,
                        o.position?.1,
                        o.size?.0,
                        o.size?.1,
                    ))
                });
            let Some(monitor) = monitor else { continue };
            let in_scene = |id: &WindowId| scene.windows.iter().any(|p| p.id == *id);
            let mut slide = Slide::new(
                monitor,
                axis,
                info.index > was_index,
                Vec::new(),
                now,
                length,
            );
            slide.leaving = self
                .drawn
                .iter()
                .filter(|(id, r)| !in_scene(id) && slide.holds(**r))
                .map(|(id, r)| (*id, *r))
                .collect();
            self.slides.insert(info.monitor, slide);
        }
    }

    fn sync_outputs(&mut self) {
        for o in &self.outputs {
            if o.removed {
                self.desk.remove_monitor(o.id);
                if let Some(layers) = &o.layers {
                    layers.destroy();
                }
                o.proxy.destroy();
            } else if let (Some((x, y)), Some((w, h))) = (o.position, o.size) {
                let rect = Rect::new(x, y, w, h);
                self.desk.set_monitor(o.id, rect, o.area.unwrap_or(rect));
            }
        }
        self.outputs.retain(|o| !o.removed);
    }

    fn close_windows(&mut self) {
        let closed: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, w)| w.closed)
            .map(|(id, _)| *id)
            .collect();
        for id in closed {
            self.desk.closed(id);
            if let Some(w) = self.windows.remove(&id) {
                if let Some(tabs) = w.tabs {
                    tabs.destroy();
                }
                w.node.destroy();
                w.proxy.destroy();
            }
            self.order.retain(|o| *o != id);
            if self.over_tabs.window == Some(id) {
                self.over_tabs = OverTabs::default();
            }
            if let Some(seat) = &mut self.seat {
                seat.hovered.take_if(|h| *h == id);
                if seat.told_focus == Some(Some(id)) {
                    seat.told_focus = None;
                }
            }
        }
    }

    fn open_windows(&mut self) {
        let mut new: Vec<_> = self
            .windows
            .iter()
            .filter(|(_, w)| w.is_new)
            .map(|(id, _)| *id)
            .collect();
        new.sort_unstable();
        for id in new {
            let parent = self.windows[&id]
                .parent
                .as_ref()
                .and_then(|p| self.window_of(p));
            let Some(w) = self.windows.get_mut(&id) else {
                continue;
            };
            w.is_new = false;
            w.proxy.use_ssd();
            w.proxy
                .set_capabilities(Capabilities::Maximize | Capabilities::Fullscreen);
            self.desk.open(
                id,
                Hints {
                    parent,
                    min: w.min,
                    max: w.max,
                },
            );
        }
    }

    fn set_up_seat(&mut self) {
        if let Some(seat) = &mut self.seat
            && seat.is_new
        {
            seat.is_new = false;
            for b in &seat.bindings {
                b.enable();
            }
            for b in &seat.pointer_bindings {
                b.enable();
            }
            // The others only to tell a tap of Super from Super+Shift.
            seat.keys.modifiers_watch(
                Modifiers::Mod4 | Modifiers::Shift | Modifiers::Ctrl | Modifiers::Mod1,
            );
        }
    }

    fn handle(&mut self, input: Input) {
        let pointer = self.seat.as_ref().map(|s| s.pointer).unwrap_or_default();
        if !matches!(
            input,
            Input::Super(_) | Input::Released(_) | Input::Repeat | Input::Hovered(_)
        ) {
            self.super_tap.spoil();
        }
        match input {
            Input::Pressed(action) => {
                if let Some(effect) = self.desk.pressed(&action) {
                    self.perform(effect);
                }
            }
            Input::Released(action) => self.desk.released(&action),
            Input::Super(down) => {
                self.desk.modifiers_changed(down);
                self.super_changed(down);
            }
            Input::OtherModifier | Input::Typed => {}
            Input::Repeat => self.desk.repeat(),
            Input::Clicked(w) if self.is_leaving(w) => {
                debug!(?w, "click on a window sliding out of its monitor, ignored");
            }
            Input::Clicked(w) => {
                if let Some(seat) = &mut self.seat
                    && seat.layer_focus == LayerFocus::Lent
                {
                    seat.told_focus = None;
                }
                self.desk.focus(w);
            }
            // A window of the workspace just left, still drawn while it slides
            // away. Focusing it would switch straight back to its workspace, and
            // a keyboard switch warps the pointer (pointer_follows_focus), which
            // counts as moving it, often onto one of these.
            Input::Hovered(w) if self.is_leaving(w) => {
                debug!(
                    ?w,
                    "pointer entered a window sliding out of its monitor, ignored"
                );
            }
            Input::Hovered(w) => {
                // Windows also slide under a pointer that never moved.
                let moved = self
                    .seat
                    .as_ref()
                    .is_some_and(|s| s.pointer != s.pointer_before);
                if self.config.focus_follows_pointer && moved && !self.desk.uses_pointer() {
                    self.desk.focus(w);
                }
            }
            Input::Grab(verb) => {
                if let Some(w) = self.seat.as_ref().and_then(|s| s.hovered) {
                    match verb {
                        PointerVerb::Move => self.desk.start_move(w, pointer),
                        PointerVerb::Resize => self.desk.start_resize(w, pointer, None),
                    }
                }
            }
            Input::MoveRequested(w) => self.desk.start_move(w, pointer),
            Input::ResizeRequested(w, edges) => {
                let pick = |a, da, b, db| {
                    if edges.contains(a) {
                        Some(da)
                    } else {
                        edges.contains(b).then_some(db)
                    }
                };
                let x = pick(Edges::Left, Direction::Left, Edges::Right, Direction::Right);
                let y = pick(Edges::Top, Direction::Up, Edges::Bottom, Direction::Down);
                self.desk.start_resize(w, pointer, Some((x, y)));
            }
            Input::CoverRequested(w, kind, on) => self.desk.set_cover(w, kind, on),
            Input::Dragged { dx, dy } => {
                if let Some(from) = self.seat.as_ref().and_then(|s| s.operation) {
                    let now = self.started.elapsed().as_millis() as u64;
                    let p = Point {
                        x: from.x + dx,
                        y: from.y + dy,
                    };
                    self.desk.pointer_moved(p, now);
                }
            }
            Input::ButtonsUp => {
                self.over_tabs.pressed = None;
                self.desk.finish_pointer();
            }
            Input::TabClicked(w) => self.desk.focus(w),
            Input::TabClosed(w) => self.perform(Effect::Close(w)),
            Input::TabPulled(w, p) => self.desk.start_tab_drag(w, p),
            Input::WorkspaceClicked(id) => self.desk.activate_workspace(id),
        }
    }

    fn perform(&mut self, effect: Effect) {
        match effect {
            Effect::Close(w) => {
                if let Some(w) = self.windows.get(&w) {
                    w.proxy.close();
                }
            }
            Effect::Spawn(command) => spawn(&command),
            Effect::Exit => {
                if let Some(wm) = &self.globals.wm {
                    wm.exit_session();
                }
            }
        }
    }

    fn is_leaving(&self, w: WindowId) -> bool {
        self.slides.values().any(|s| s.is_leaving(w))
    }

    fn hover_empty_monitor(&mut self) {
        if let Some(seat) = &self.seat
            && self.config.focus_follows_pointer
            && seat.pointer != seat.pointer_before
            && !self.desk.uses_pointer()
            && self.desk.is_empty_at(seat.pointer)
        {
            self.desk.focus_monitor_at(seat.pointer);
        }
    }

    fn manage_windows(&mut self, scene: &Scene, now: Instant) {
        for Placed { id, show, .. } in &scene.windows {
            let Some(w) = self.windows.get_mut(id) else {
                continue;
            };
            let fullscreen = match show {
                Show::Fullscreen { monitor } => Some(*monitor),
                _ => None,
            };
            if w.told.fullscreen != fullscreen {
                match fullscreen {
                    Some(monitor) => {
                        if let Some(o) = self.outputs.iter().find(|o| o.id == monitor) {
                            w.proxy.fullscreen(&o.proxy);
                            w.proxy.inform_fullscreen();
                        }
                    }
                    None => {
                        w.proxy.exit_fullscreen();
                        w.proxy.inform_not_fullscreen();
                        // Its size is up in the air until it gets a new one.
                        w.told.size = None;
                    }
                }
                w.told.fullscreen = fullscreen;
            }
            let maximized = matches!(show, Show::Maximized { .. });
            if w.told.maximized != maximized {
                if maximized {
                    w.proxy.inform_maximized();
                } else {
                    w.proxy.inform_unmaximized();
                }
                w.told.maximized = maximized;
            }
            let tiled = match show {
                Show::Tiled { .. } | Show::Preview { .. } | Show::Maximized { .. } => true,
                Show::Floating { .. } | Show::Unsized => false,
                Show::Carried { .. } | Show::Fullscreen { .. } => continue,
            };
            if w.told.tiled != Some(tiled) {
                w.proxy
                    .set_tiled(if tiled { ALL_EDGES } else { Edges::None });
                w.told.tiled = Some(tiled);
            }
            let size = match show {
                Show::Tiled { rect, .. } | Show::Maximized { rect } | Show::Floating { rect } => {
                    rect.size()
                }
                // Big enough to fill its spot, and otherwise left alone: a
                // drag shouldn't make every app on screen redo its layout.
                Show::Preview { rect, .. } => {
                    let (width, height) = w.told.size.unwrap_or_default();
                    (width.max(rect.w), height.max(rect.h))
                }
                Show::Unsized => (0, 0),
                Show::Carried { .. } | Show::Fullscreen { .. } => continue,
            };
            // Sliding, it is cropped down to size and not left too small:
            // apps only get smaller once it's there.
            let size = match w.told.size {
                Some(told) if self.tweens.is_moving(*id, now) => {
                    (size.0.max(told.0), size.1.max(told.1))
                }
                _ => size,
            };
            if w.told.size != Some(size) {
                w.proxy.propose_dimensions(size.0, size.1);
                w.told.size = Some(size);
            }
        }
    }

    fn manage_seat(&mut self, scene: &Scene, by_key: bool, focus_before: Option<Rect>) {
        let uses_pointer = self.desk.uses_pointer();
        let focus_rect = self.desk.focus_rect();
        let Some(seat) = &mut self.seat else { return };

        match (uses_pointer, seat.operation) {
            (true, None) => {
                seat.proxy.op_start_pointer();
                seat.operation = Some(seat.pointer);
            }
            (false, Some(_)) => {
                seat.proxy.op_end();
                seat.operation = None;
            }
            _ => {}
        }

        if !self.locked
            && seat.layer_focus != LayerFocus::Taken
            && seat.told_focus != Some(scene.focus)
        {
            match scene.focus.and_then(|id| self.windows.get(&id)) {
                Some(w) => seat.proxy.focus_window(&w.proxy),
                None => seat.proxy.clear_focus(),
            }
            seat.told_focus = Some(scene.focus);
        }

        if self.config.pointer_follows_focus
            && by_key
            && focus_rect != focus_before
            && let Some(r) = focus_rect
            && !r.contains(seat.pointer)
        {
            seat.proxy.pointer_warp(r.x + r.w / 2, r.y + r.h / 2);
        }
        seat.pointer_before = seat.pointer;
    }

    fn manage_workspaces(&mut self, qh: &QueueHandle<Self>) {
        let Some(workspaces) = &mut self.workspaces else {
            return;
        };
        let outputs = self.outputs.iter().map(|o| (o.id, &o.proxy));
        workspaces.sync(&self.desk.workspaces(), outputs, qh);
        workspaces.drop_groups(|id| self.outputs.iter().any(|o| o.id == id));
    }

    /// River starts a manage sequence for this by itself.
    pub fn workspace_clicked(&mut self, id: WorkspaceId) {
        if !self.locked {
            self.inputs.push(Input::WorkspaceClicked(id));
        }
    }

    pub fn input_settings(&self) -> InputSettings {
        self.config.input
    }

    fn super_changed(&mut self, down: bool) {
        let Some(seat) = &self.seat else { return };
        // Older rivers don't say when a key nobody bound was pressed, so
        // Super+anything would count.
        if self.config.super_tap.is_none() || seat.proxy.version() < 7 {
            return;
        }
        if down {
            seat.proxy.notify_next_keyboard_input();
        }
        if self.super_tap.super_changed(down)
            && !self.locked
            && let Some(action) = self.config.super_tap.clone()
        {
            if let Some(effect) = self.desk.pressed(&action) {
                self.perform(effect);
            }
            self.desk.released(&action);
        }
    }

    /// Nothing held down survives it: river doesn't say when it is let go.
    fn lock(&mut self) {
        self.locked = true;
        self.inputs.extend([Input::Super(false), Input::ButtonsUp]);
    }

    /// River leaves giving the keyboard back to us.
    fn unlock(&mut self) {
        self.locked = false;
        if let Some(seat) = &mut self.seat {
            seat.told_focus = None;
        }
    }

    // Render: positions, borders, tab bars

    fn render(&mut self, qh: &QueueHandle<Self>) {
        let scene = self.desk.scene();
        let now = Instant::now();
        let mut leaving = HashMap::new();
        for slide in self.slides.values() {
            for (id, r) in &slide.leaving {
                leaving.insert(*id, (slide.going(*r, now), slide.monitor));
            }
        }
        for (id, w) in &mut self.windows {
            if scene.windows.iter().any(|p| p.id == *id) {
                continue;
            }
            match leaving.get(id) {
                Some((r, monitor)) => {
                    w.proxy.show();
                    w.node.set_position(r.x, r.y);
                    clip_to(&w.proxy, *r, *monitor);
                }
                None => {
                    w.proxy.hide();
                    self.drawn.remove(id);
                }
            }
        }
        for placed in &scene.windows {
            self.render_window(placed, qh);
        }
        self.render_highlight(scene.hint, qh);

        let order: Vec<_> = scene.windows.iter().map(|p| p.id).collect();
        if order != self.order || self.highlight.as_ref().is_some_and(|h| h.shown.is_some()) {
            let carried = scene
                .windows
                .iter()
                .filter(|p| matches!(p.show, Show::Carried { .. }))
                .count();
            let (below, above) = order.split_at(order.len() - carried);
            for id in below {
                if let Some(w) = self.windows.get(id) {
                    w.node.place_top();
                }
            }
            if let Some(h) = &self.highlight {
                h.node.place_top();
            }
            for id in above {
                if let Some(w) = self.windows.get(id) {
                    w.node.place_top();
                }
            }
            self.order = order;
        }
        if let Some(wm) = &self.globals.wm {
            wm.render_finish();
        }
    }

    fn render_window(&mut self, placed: &Placed, qh: &QueueHandle<Self>) {
        let Some(w) = self.windows.get_mut(&placed.id) else {
            return;
        };
        let accent = self.config.theme.accent;
        let (rect, tabs) = match &placed.show {
            Show::Tiled { rect, tabs } | Show::Preview { rect, tabs } => (*rect, tabs.as_ref()),
            Show::Floating { rect } | Show::Maximized { rect } | Show::Carried { rect } => {
                (*rect, None)
            }
            Show::Fullscreen { .. } => {
                w.proxy.show();
                return;
            }
            Show::Unsized => {
                w.proxy.hide();
                return;
            }
        };
        w.proxy.show();

        let (width, height) = w.size;
        if let Show::Carried { .. } = placed.show {
            // Always its top left corner: river 0.5.2 draws the border in the
            // wrong place around a crop that starts further in.
            let shown = rect.w.min(width);
            w.node.set_position(rect.x + (rect.w - shown) / 2, rect.y);
            w.proxy
                .set_content_clip_box(0, 0, shown, rect.h.min(height));
        } else {
            let now = Instant::now();
            let mut drawn = self.tweens.at(placed.id, now).unwrap_or(rect);
            match self.slides.values().find(|s| s.holds(rect)) {
                Some(slide) => {
                    drawn = slide.coming(drawn, now);
                    clip_to(&w.proxy, drawn, slide.monitor);
                }
                None => w.proxy.set_clip_box(0, 0, 0, 0),
            }
            self.drawn.insert(placed.id, drawn);
            w.node.set_position(drawn.x, drawn.y);
            if width > drawn.w || height > drawn.h {
                w.proxy.set_content_clip_box(0, 0, drawn.w, drawn.h);
            } else {
                w.proxy.set_content_clip_box(0, 0, 0, 0);
            }
        }

        let border = match placed.outline {
            Outline::Focused => self.config.settings.border,
            Outline::None => 0,
        };
        let edges = if tabs.is_some() {
            Edges::Left | Edges::Right | Edges::Bottom
        } else {
            ALL_EDGES
        };
        let channel = |c: u8| u32::from(c) * 0x0101_0101;
        w.proxy.set_borders(
            edges,
            border,
            channel(accent.r),
            channel(accent.g),
            channel(accent.b),
            u32::MAX,
        );
        match tabs {
            Some(bar) => self.render_tabs(placed.id, rect, bar, qh),
            None => {
                if let Some(tabs) = w.tabs.take() {
                    tabs.destroy();
                }
            }
        }
    }

    fn render_tabs(&mut self, id: WindowId, window: Rect, tabs: &TabBar, qh: &QueueHandle<Self>) {
        let titles = tabs
            .tabs
            .iter()
            .map(|t| match self.windows.get(t) {
                Some(w) if !w.title.is_empty() => w.title.clone(),
                Some(w) => w.app_id.clone(),
                None => String::new(),
            })
            .collect();
        let (Some(compositor), Some(shm)) = (&self.globals.compositor, &self.globals.shm) else {
            return;
        };
        let Some(w) = self.windows.get_mut(&id) else {
            return;
        };
        let surface = w.tabs.get_or_insert_with(|| {
            let surface = compositor.create_surface(qh, id);
            TabSurface {
                decoration: w.proxy.get_decoration_above(&surface, qh, ()),
                surface,
                painted: None,
                scale: 1,
            }
        });
        surface
            .decoration
            .set_offset(tabs.rect.x - window.x, tabs.rect.y - window.y);
        let bar = Bar {
            width: tabs.rect.w,
            height: tabs.rect.h,
            scale: surface.scale,
            titles,
            active: tabs.active,
            focused: tabs.focused,
        };
        if surface.painted.as_ref() == Some(&bar) {
            return;
        }
        let pixels = self.painter.paint(&bar);
        let (width, height, stride, len) =
            (pixels.width, pixels.height, pixels.stride(), pixels.len());
        let memory = match pixels.into_memfd() {
            Ok(memory) => memory,
            Err(e) => return warn!("no memory for a tab bar: {e}"),
        };
        let pool = shm.create_pool(std::os::fd::AsFd::as_fd(&memory), len, qh, ());
        let buffer = pool.create_buffer(0, width, height, stride, wl_shm::Format::Argb8888, qh, ());
        pool.destroy();
        surface.decoration.sync_next_commit();
        surface.surface.set_buffer_scale(bar.scale);
        surface.surface.attach(Some(&buffer), 0, 0);
        surface.surface.damage_buffer(0, 0, width, height);
        surface.surface.commit();
        surface.painted = Some(bar);
    }

    fn render_highlight(&mut self, hint: Option<Rect>, qh: &QueueHandle<Self>) {
        let g = &self.globals;
        let (Some(wm), Some(compositor), Some(viewporter), Some(pixels)) =
            (&g.wm, &g.compositor, &g.viewporter, &g.pixels)
        else {
            return;
        };
        if hint.is_none() && self.highlight.is_none() {
            return;
        }
        let h = self.highlight.get_or_insert_with(|| {
            let surface = compositor.create_surface(qh, ());
            // Looking at it is all anyone can do.
            let nowhere = compositor.create_region(qh, ());
            surface.set_input_region(Some(&nowhere));
            nowhere.destroy();
            let shell_surface = wm.get_shell_surface(&surface, qh, ());
            Highlight {
                viewport: viewporter.get_viewport(&surface, qh, ()),
                node: shell_surface.get_node(qh, ()),
                shell_surface,
                surface,
                shown: None,
            }
        });
        if h.shown == hint {
            return;
        }
        match hint {
            Some(r) => {
                h.node.set_position(r.x, r.y);
                let a = self.config.theme.accent;
                // Premultiplied, a bit under half see-through.
                let channel = |c: u8| (u32::from(c) * 0x0101_0101) / 5 * 2;
                let buffer = pixels.create_u32_rgba_buffer(
                    channel(a.r),
                    channel(a.g),
                    channel(a.b),
                    channel(255),
                    qh,
                    (),
                );
                h.viewport.set_destination(r.w.max(1), r.h.max(1));
                h.surface.attach(Some(&buffer), 0, 0);
                h.surface.damage_buffer(0, 0, 1, 1);
            }
            None => h.surface.attach(None, 0, 0),
        }
        h.shell_surface.sync_next_commit();
        h.surface.commit();
        h.shown = hint;
    }

    // Our own tab bars

    fn tab_under_pointer(&self) -> Option<WindowId> {
        let id = self.over_tabs.window?;
        let bar = self.windows.get(&id)?.tabs.as_ref()?.painted.as_ref()?;
        let scene = self.desk.scene();
        let placed = scene.windows.iter().find(|p| p.id == id)?;
        match &placed.show {
            Show::Tiled {
                tabs: Some(tabs), ..
            } => tabs.tabs.get(bar.tab_at(self.over_tabs.x)).copied(),
            _ => None,
        }
    }

    fn tab_button(&mut self, button: u32, pressed: bool) {
        if !pressed {
            self.over_tabs.pressed = None;
            return;
        }
        let Some(tab) = self.tab_under_pointer() else {
            return;
        };
        match button {
            BTN_LEFT => {
                self.over_tabs.pressed = Some((tab, self.over_tabs.x, self.over_tabs.y));
                self.inputs.push(Input::TabClicked(tab));
            }
            BTN_MIDDLE => self.inputs.push(Input::TabClosed(tab)),
            _ => return,
        }
        self.nudge();
    }

    fn tab_motion(&mut self) {
        if let Some((tab, x, y)) = self.over_tabs.pressed
            && (self.over_tabs.x - x).hypot(self.over_tabs.y - y) > TAB_PULL
        {
            self.over_tabs.pressed = None;
            // River says where the pointer is at the next manage sequence.
            self.inputs.push(Input::TabPulled(tab, Point::default()));
            self.nudge();
        }
    }
}

const ALL_EDGES: Edges = Edges::Top
    .union(Edges::Bottom)
    .union(Edges::Left)
    .union(Edges::Right);

/// Keeps a sliding window, borders and tab bar included, off the monitors next
/// door.
fn clip_to(window: &RiverWindowV1, at: Rect, monitor: Rect) {
    // The box is the window's own, and borders and tabs stick out of it.
    const OUTSIDE: i32 = 64;
    let x = monitor.x.max(at.x - OUTSIDE) - at.x;
    let y = monitor.y.max(at.y - OUTSIDE) - at.y;
    let right = monitor.right().min(at.right() + OUTSIDE) - at.x;
    let bottom = monitor.bottom().min(at.bottom() + OUTSIDE) - at.y;
    // Nothing of it on the monitor: a 1x1 corner, since 0 would show it all.
    window.set_clip_box(x, y, (right - x).max(1), (bottom - y).max(1));
}

fn spawn(command: &str) {
    let child = Command::new("/bin/sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .env_remove("WAYLAND_DEBUG")
        .process_group(0)
        .spawn();
    match child {
        // Somebody has to collect it when it exits.
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => warn!("can't run {command:?}: {e}"),
    }
}

// Events

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        app: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        let g = &mut app.globals;
        // The versions this was written against. Older ones of the first two
        // lack requests we rely on, so they count as missing.
        match interface.as_str() {
            "river_window_manager_v1" if version >= 5 => {
                g.wm = Some(registry.bind(name, version.min(7), qh, ()));
            }
            "river_xkb_bindings_v1" if version >= 3 => {
                g.keys = Some(registry.bind(name, 3, qh, ()));
            }
            "river_layer_shell_v1" => g.layers = Some(registry.bind(name, 1, qh, ())),
            "river_workspace_manager_v1" => {
                app.workspaces = Some(Workspaces::new(registry.bind(name, 1, qh, ())));
            }
            "river_input_manager_v1" if app.config.input.repeat.is_some() => {
                drop(registry.bind::<RiverInputManagerV1, _, _>(name, 1, qh, ()));
            }
            "river_libinput_config_v1" if app.config.input.acceleration.is_some() => {
                drop(registry.bind::<RiverLibinputConfigV1, _, _>(name, 1, qh, ()));
            }
            "wl_compositor" => g.compositor = Some(registry.bind(name, version.min(6), qh, ())),
            "wl_shm" => g.shm = Some(registry.bind(name, 1, qh, ())),
            "wp_viewporter" => g.viewporter = Some(registry.bind(name, 1, qh, ())),
            "wp_single_pixel_buffer_manager_v1" => {
                g.pixels = Some(registry.bind(name, 1, qh, ()));
            }
            "wp_cursor_shape_manager_v1" => {
                g.cursor_shapes = Some(registry.bind(name, 1, qh, ()));
            }
            "wl_seat" => drop(registry.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ())),
            _ => {}
        }
    }
}

impl Dispatch<RiverWindowManagerV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &RiverWindowManagerV1,
        event: river_window_manager_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use river_window_manager_v1::Event;
        match event {
            Event::Unavailable => {
                warn!("another window manager is already running");
                app.done = true;
            }
            Event::Finished => app.done = true,
            Event::ManageStart => app.manage(qh),
            Event::RenderStart => app.render(qh),
            Event::Window { id: proxy } => {
                let id = WindowId(app.id());
                app.windows.insert(
                    id,
                    Window {
                        node: proxy.get_node(qh, ()),
                        proxy,
                        title: String::new(),
                        app_id: String::new(),
                        parent: None,
                        min: (0, 0),
                        max: (0, 0),
                        size: (0, 0),
                        is_new: true,
                        closed: false,
                        told: Told::default(),
                        tabs: None,
                    },
                );
            }
            Event::Output { id: proxy } => {
                let id = MonitorId(app.id());
                let layers = app
                    .globals
                    .layers
                    .as_ref()
                    .map(|l| l.get_output(&proxy, qh, id));
                app.outputs.push(Output {
                    id,
                    proxy,
                    layers,
                    position: None,
                    size: None,
                    area: None,
                    removed: false,
                });
            }
            Event::Seat { id: proxy } => {
                if app.seat.is_some() {
                    info!("ignoring a second seat");
                    return;
                }
                let Some(keys) = &app.globals.keys else {
                    return;
                };
                let bindings = app
                    .config
                    .bindings
                    .iter()
                    .map(|(combo, action)| {
                        let mods = Modifiers::from_bits_retain(combo.modifiers);
                        let bound = Bound {
                            action: action.clone(),
                            when_locked: combo.is_media_key(),
                        };
                        keys.get_xkb_binding(&proxy, combo.keysym, mods, qh, bound)
                    })
                    .collect();
                let pointer_bindings = [
                    (BTN_LEFT, PointerVerb::Move),
                    (BTN_RIGHT, PointerVerb::Resize),
                ]
                .into_iter()
                .map(|(button, verb)| proxy.get_pointer_binding(button, Modifiers::Mod4, qh, verb))
                .collect();
                app.seat = Some(Seat {
                    keys: keys.get_seat(&proxy, qh, ()),
                    bindings,
                    pointer_bindings,
                    _layers: app
                        .globals
                        .layers
                        .as_ref()
                        .map(|l| l.get_seat(&proxy, qh, ())),
                    proxy,
                    is_new: true,
                    pointer: Point::default(),
                    pointer_before: Point::default(),
                    hovered: None,
                    operation: None,
                    layer_focus: LayerFocus::None,
                    told_focus: None,
                });
            }
            Event::SessionLocked => app.lock(),
            Event::SessionUnlocked => app.unlock(),
        }
    }

    event_created_child!(App, RiverWindowManagerV1, [
        river_window_manager_v1::EVT_WINDOW_OPCODE => (RiverWindowV1, ()),
        river_window_manager_v1::EVT_OUTPUT_OPCODE => (RiverOutputV1, ()),
        river_window_manager_v1::EVT_SEAT_OPCODE => (RiverSeatV1, ()),
    ]);
}

impl Dispatch<RiverWindowV1, ()> for App {
    fn event(
        app: &mut Self,
        proxy: &RiverWindowV1,
        event: river_window_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_window_v1::Event;
        let Some(id) = app.window_of(proxy) else {
            return;
        };
        let Some(w) = app.windows.get_mut(&id) else {
            return;
        };
        match event {
            Event::Closed => w.closed = true,
            Event::DimensionsHint {
                min_width,
                min_height,
                max_width,
                max_height,
            } => {
                w.min = (min_width, min_height);
                w.max = (max_width, max_height);
            }
            Event::Dimensions { width, height } => {
                w.size = (width, height);
                app.desk.sized(id, w.size);
            }
            Event::AppId { app_id } => w.app_id = app_id.unwrap_or_default(),
            Event::Title { title } => w.title = title.unwrap_or_default(),
            Event::Parent { parent } => w.parent = parent,
            Event::PointerMoveRequested { .. } => app.inputs.push(Input::MoveRequested(id)),
            Event::PointerResizeRequested {
                edges: WEnum::Value(edges),
                ..
            } => app.inputs.push(Input::ResizeRequested(id, edges)),
            Event::MaximizeRequested => {
                let input = Input::CoverRequested(id, CoverKind::Maximized, true);
                app.inputs.push(input);
            }
            Event::UnmaximizeRequested => {
                let input = Input::CoverRequested(id, CoverKind::Maximized, false);
                app.inputs.push(input);
            }
            Event::FullscreenRequested { .. } => {
                let input = Input::CoverRequested(id, CoverKind::Fullscreen, true);
                app.inputs.push(input);
            }
            Event::ExitFullscreenRequested => {
                let input = Input::CoverRequested(id, CoverKind::Fullscreen, false);
                app.inputs.push(input);
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverOutputV1, ()> for App {
    fn event(
        app: &mut Self,
        proxy: &RiverOutputV1,
        event: river_output_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_output_v1::Event;
        let Some(o) = app.outputs.iter_mut().find(|o| o.proxy == *proxy) else {
            return;
        };
        match event {
            Event::Removed => o.removed = true,
            Event::Position { x, y } => o.position = Some((x, y)),
            Event::Dimensions { width, height } => o.size = Some((width, height)),
            _ => {}
        }
    }
}

impl Dispatch<RiverLayerShellOutputV1, MonitorId> for App {
    fn event(
        app: &mut Self,
        _: &RiverLayerShellOutputV1,
        event: river_layer_shell_output_v1::Event,
        id: &MonitorId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let river_layer_shell_output_v1::Event::NonExclusiveArea {
            x,
            y,
            width,
            height,
        } = event;
        if let Some(o) = app.outputs.iter_mut().find(|o| o.id == *id) {
            o.area = Some(Rect::new(x, y, width, height));
        }
    }
}

impl Dispatch<RiverSeatV1, ()> for App {
    fn event(
        app: &mut Self,
        proxy: &RiverSeatV1,
        event: river_seat_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_seat_v1::Event;
        let window = match &event {
            Event::PointerEnter { window } | Event::WindowInteraction { window } => {
                app.window_of(window)
            }
            _ => None,
        };
        let Some(seat) = app.seat.as_mut().filter(|s| s.proxy == *proxy) else {
            return;
        };
        match event {
            Event::Removed => app.seat = None,
            Event::PointerEnter { .. } => {
                seat.hovered = window;
                app.inputs.extend(window.map(Input::Hovered));
            }
            Event::PointerLeave => seat.hovered = None,
            // A click on a tab bar comes in twice: here as a click on the tab in
            // front, and through our own pointer as the tab it really was.
            Event::WindowInteraction { .. } if window == app.over_tabs.window => {}
            Event::WindowInteraction { .. } => app.inputs.extend(window.map(Input::Clicked)),
            Event::OpDelta { dx, dy } => app.inputs.push(Input::Dragged { dx, dy }),
            Event::OpRelease => app.inputs.push(Input::ButtonsUp),
            Event::KeyboardInput => app.inputs.push(Input::Typed),
            Event::PointerPosition { x, y } => {
                seat.pointer = Point { x, y };
                for input in &mut app.inputs {
                    if let Input::TabPulled(_, p) = input {
                        *p = seat.pointer;
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverLayerShellSeatV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &RiverLayerShellSeatV1,
        event: river_layer_shell_seat_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_layer_shell_seat_v1::Event;
        let Some(seat) = &mut app.seat else { return };
        seat.layer_focus = match event {
            Event::FocusExclusive => LayerFocus::Taken,
            Event::FocusNonExclusive => LayerFocus::Lent,
            Event::FocusNone => {
                seat.told_focus = None;
                LayerFocus::None
            }
        };
    }
}

impl Dispatch<RiverXkbBindingV1, Bound> for App {
    fn event(
        app: &mut Self,
        _: &RiverXkbBindingV1,
        event: river_xkb_binding_v1::Event,
        Bound {
            action,
            when_locked,
        }: &Bound,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use river_xkb_binding_v1::Event;
        match event {
            Event::Pressed if app.locked && !when_locked => {}
            Event::Pressed => app.inputs.push(Input::Pressed(action.clone())),
            Event::Released => app.inputs.push(Input::Released(action.clone())),
            Event::StopRepeat => {}
        }
    }
}

impl Dispatch<RiverXkbBindingsSeatV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &RiverXkbBindingsSeatV1,
        event: river_xkb_bindings_seat_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let river_xkb_bindings_seat_v1::Event::ModifiersUpdate {
            old: WEnum::Value(old),
            new: WEnum::Value(new),
        } = event
        {
            let changed = old ^ new;
            if changed.intersects(Modifiers::Shift | Modifiers::Ctrl | Modifiers::Mod1) {
                app.inputs.push(Input::OtherModifier);
            }
            if changed.contains(Modifiers::Mod4) {
                app.inputs.push(Input::Super(new.contains(Modifiers::Mod4)));
            }
        }
    }
}

impl Dispatch<RiverPointerBindingV1, PointerVerb> for App {
    fn event(
        app: &mut Self,
        _: &RiverPointerBindingV1,
        event: river_pointer_binding_v1::Event,
        verb: &PointerVerb,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let river_pointer_binding_v1::Event::Pressed = event
            && !app.locked
        {
            app.inputs.push(Input::Grab(*verb));
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for App {
    fn event(
        app: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        else {
            return;
        };
        // The last mouse going away takes the pointer with it for good, and
        // the next one needs a new one.
        match (caps.contains(wl_seat::Capability::Pointer), &app.wl_pointer) {
            (true, None) => {
                let pointer = seat.get_pointer(qh, ());
                let shape = app
                    .globals
                    .cursor_shapes
                    .as_ref()
                    .map(|m| m.get_pointer(&pointer, qh, ()));
                app.wl_pointer = Some((pointer, shape));
            }
            (false, Some(_)) => {
                if let Some((pointer, shape)) = app.wl_pointer.take() {
                    if let Some(shape) = shape {
                        shape.destroy();
                    }
                    pointer.release();
                }
                app.over_tabs = OverTabs::default();
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for App {
    fn event(
        app: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_pointer::Event;
        match event {
            Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
            } => {
                app.over_tabs = OverTabs {
                    window: surface.data::<WindowId>().copied(),
                    x: surface_x,
                    y: surface_y,
                    pressed: None,
                };
                if let Some((_, Some(shape))) = &app.wl_pointer {
                    shape.set_shape(serial, Shape::Default);
                }
            }
            Event::Leave { .. } => app.over_tabs = OverTabs::default(),
            Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                (app.over_tabs.x, app.over_tabs.y) = (surface_x, surface_y);
                app.tab_motion();
            }
            Event::Button { button, state, .. } => {
                let pressed = state == WEnum::Value(wl_pointer::ButtonState::Pressed);
                app.tab_button(button, pressed);
            }
            _ => {}
        }
    }
}

/// Tab bars. They carry the window they belong to.
impl Dispatch<WlSurface, WindowId> for App {
    fn event(
        app: &mut Self,
        _: &WlSurface,
        event: wl_surface::Event,
        id: &WindowId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = event
            && let Some(tabs) = app.windows.get_mut(id).and_then(|w| w.tabs.as_mut())
            && tabs.scale != factor
        {
            tabs.scale = factor;
            app.nudge();
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for App {
    fn event(
        _: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            buffer.destroy();
        }
    }
}

delegate_noop!(App: RiverXkbBindingsV1);
delegate_noop!(App: RiverLayerShellV1);
delegate_noop!(App: RiverNodeV1);
delegate_noop!(App: RiverDecorationV1);
delegate_noop!(App: RiverShellSurfaceV1);
delegate_noop!(App: WlCompositor);
delegate_noop!(App: wayland_client::protocol::wl_region::WlRegion);
delegate_noop!(App: ignore WlShm);
delegate_noop!(App: WlShmPool);
delegate_noop!(App: ignore WlSurface);
delegate_noop!(App: WpViewporter);
delegate_noop!(App: WpViewport);
delegate_noop!(App: WpSinglePixelBufferManagerV1);
delegate_noop!(App: WpCursorShapeManagerV1);
delegate_noop!(App: WpCursorShapeDeviceV1);
