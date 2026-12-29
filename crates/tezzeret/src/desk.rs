//! Monitors, workspaces and windows: everything the window manager decides,
//! and nothing about how river is told. In goes what happened, out comes a
//! [`Scene`].

use std::collections::BTreeMap;

use cosmic_tree::{
    Arrival, Axis, Detached, Direction, Drag, Focus, Frame, Gaps, Grow, Key, Outcome, Point, Rect,
    Sides, SplitDrag, Swap, Tiling,
};

use crate::action::{Action, Target};

pub const TAB_HEIGHT: i32 = 24;
const RESIZE_FIRST_PX: i32 = 12;
const RESIZE_MAX_PX: i32 = 20;
const FLOAT_MIN: i32 = 80;
/// How much of a dragged window is shown around the pointer.
const CARRIED: (i32, i32) = (480, 300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MonitorId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorkspaceId(u32);

/// A workspace the way a panel shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub id: WorkspaceId,
    pub monitor: MonitorId,
    /// Its place on that monitor, counted from 0.
    pub index: u32,
    /// The one its monitor is showing.
    pub active: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Settings {
    pub gaps: Gaps,
    pub border: i32,
    /// The direction workspaces are next to each other in. Moving off the
    /// screen along it changes workspace, across it changes monitor.
    pub workspace_axis: Axis,
}

/// What a window said about itself when it opened.
#[derive(Debug, Clone, Copy, Default)]
pub struct Hints {
    pub parent: Option<WindowId>,
    pub min: (i32, i32),
    pub max: (i32, i32),
}

impl Hints {
    /// Dialogs, and windows that can't be resized anyway.
    fn wants_to_float(&self) -> bool {
        let fixed = |min: i32, max: i32| min > 0 && min == max;
        self.parent.is_some() || (fixed(self.min.0, self.max.0) && fixed(self.min.1, self.max.1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FloatPlace {
    /// The window picks its size first, and then it gets centred.
    Unsized,
    At(Rect),
}

#[derive(Debug, Clone, Copy)]
struct Floating {
    id: WindowId,
    place: FloatPlace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverKind {
    Maximized,
    Fullscreen,
}

/// A window in front of its whole workspace. It keeps its place underneath.
#[derive(Debug, Clone, Copy)]
struct Cover {
    window: WindowId,
    kind: CoverKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    Tiles,
    Floating,
}

#[derive(Debug)]
struct Workspace {
    id: WorkspaceId,
    tiling: Tiling<WindowId>,
    /// Bottom to top.
    floating: Vec<Floating>,
    last_layer: Layer,
    cover: Option<Cover>,
    /// Super+Y turns this off: then everything floats.
    tiles: bool,
}

impl Workspace {
    fn new(id: WorkspaceId) -> Self {
        Self {
            id,
            tiling: Tiling::new(),
            floating: Vec::new(),
            last_layer: Layer::Tiles,
            cover: None,
            tiles: true,
        }
    }

    fn is_empty(&self) -> bool {
        self.tiling.is_empty() && self.floating.is_empty()
    }

    fn holds(&self, w: WindowId) -> bool {
        self.is_floating(w) || self.tiling.contains(w)
    }

    fn is_floating(&self, w: WindowId) -> bool {
        self.floating.iter().any(|f| f.id == w)
    }

    fn layer(&self) -> Layer {
        match self.last_layer {
            Layer::Floating if !self.floating.is_empty() => Layer::Floating,
            Layer::Tiles if self.tiling.is_empty() && !self.floating.is_empty() => Layer::Floating,
            _ => Layer::Tiles,
        }
    }

    /// Who gets the keyboard. Nobody while a group is selected.
    fn focused(&self) -> Option<WindowId> {
        if let Some(cover) = self.cover {
            return Some(cover.window);
        }
        match self.layer() {
            Layer::Floating => self.floating.last().map(|f| f.id),
            Layer::Tiles => self.tiling.focused_window(),
        }
    }

    fn focus(&mut self, w: WindowId) {
        if self.cover.is_some_and(|c| c.window != w) {
            self.cover = None;
        }
        if let Some(i) = self.floating.iter().position(|f| f.id == w) {
            let f = self.floating.remove(i);
            self.floating.push(f);
            self.last_layer = Layer::Floating;
        } else if self.tiling.contains(w) {
            self.tiling.focus_window(w);
            self.last_layer = Layer::Tiles;
        }
    }

    fn float(&mut self, id: WindowId, place: FloatPlace) {
        self.floating.push(Floating { id, place });
        self.last_layer = Layer::Floating;
    }

    fn remove(&mut self, w: WindowId) {
        self.cover.take_if(|c| c.window == w);
        self.floating.retain(|f| f.id != w);
        self.tiling.remove(w);
    }

    /// Takes out what is focused, to go to another workspace.
    fn take_focused(&mut self) -> Option<Taken> {
        if let Some(cover) = self.cover.take() {
            self.focus(cover.window);
        }
        match self.layer() {
            Layer::Floating => self.floating.pop().map(Taken::Floating),
            Layer::Tiles => self.tiling.detach_focused().map(Taken::Tiled),
        }
    }

    fn put(&mut self, taken: Taken, arrival: Arrival, frame: &Frame) {
        match taken {
            Taken::Floating(f) => {
                let place = match f.place {
                    FloatPlace::At(r) => FloatPlace::At(middle_of(frame.area, r.size())),
                    FloatPlace::Unsized => FloatPlace::Unsized,
                };
                self.float(f.id, place);
            }
            Taken::Tiled(piece) if self.tiles => {
                self.cover.take_if(|c| c.kind == CoverKind::Maximized);
                self.tiling.attach(piece, arrival, frame);
                self.last_layer = Layer::Tiles;
            }
            Taken::Tiled(piece) => {
                for w in piece.windows() {
                    self.float(w, FloatPlace::Unsized);
                }
            }
        }
    }
}

#[derive(Debug)]
enum Taken {
    Tiled(Detached<WindowId>),
    Floating(Floating),
}

#[derive(Debug)]
struct Monitor {
    id: MonitorId,
    rect: Rect,
    /// Without panels.
    area: Rect,
    /// Never empty, and the last one never has windows (see [`Monitor::tidy`]).
    workspaces: Vec<Workspace>,
    active: usize,
}

impl Monitor {
    fn active(&self) -> &Workspace {
        &self.workspaces[self.active]
    }

    fn active_mut(&mut self) -> &mut Workspace {
        &mut self.workspaces[self.active]
    }

    fn index_of(&self, id: WorkspaceId) -> Option<usize> {
        self.workspaces.iter().position(|w| w.id == id)
    }

    fn frame(&self, gaps: Gaps) -> Frame {
        Frame {
            area: self.area,
            output: self.rect.size(),
            gaps,
        }
    }

    /// Workspaces come and go as needed: exactly one empty one at the end,
    /// and no others except the one being looked at.
    fn tidy(&mut self, mut fresh: impl FnMut() -> Workspace) {
        let last = self.workspaces.len() - 1;
        let looked_at = self.active().id;
        // The old last one is kept if it will do, so that panels don't see it
        // replaced by another.
        let mut index = 0..;
        let active = self.active;
        self.workspaces.retain(|ws| {
            let i = index.next();
            !ws.is_empty() || i == Some(active) || i == Some(last)
        });
        if let [.., looked_at_too, end] = &self.workspaces[..]
            && looked_at_too.is_empty()
            && end.is_empty()
        {
            // One of the two is being looked at.
            let spare = if end.id == looked_at { 2 } else { 1 };
            self.workspaces.remove(self.workspaces.len() - spare);
        }
        if self.workspaces.last().is_none_or(|ws| !ws.is_empty()) {
            self.workspaces.push(fresh());
        }
        self.active = self.index_of(looked_at).unwrap_or(0);
    }
}

#[derive(Debug)]
enum Mode {
    Normal,
    /// Super+R is down.
    Resizing {
        grow: Grow,
        /// The arrow that is down, and how far its last step went.
        held: Option<(Direction, i32)>,
    },
    /// Super+X is down.
    Swapping {
        workspace: WorkspaceId,
        swap: Swap<WindowId>,
    },
    Dragging {
        drag: Drag<WindowId>,
        /// The workspace the pointer is over.
        over: WorkspaceId,
        pointer: Point,
    },
    MovingFloat {
        window: WindowId,
        start: Rect,
        origin: Point,
    },
    ResizingFloat {
        window: WindowId,
        start: Rect,
        edges: (Direction, Direction),
        origin: Point,
    },
    DraggingSplit {
        workspace: WorkspaceId,
        split: SplitDrag,
        origin: Point,
    },
}

/// What the outside has to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Close(WindowId),
    Spawn(String),
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    None,
    Focused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabBar {
    pub rect: Rect,
    pub tabs: Vec<WindowId>,
    pub active: usize,
    pub focused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Show {
    /// At this rectangle, cropped to it.
    Tiled {
        rect: Rect,
        tabs: Option<TabBar>,
    },
    /// Like tiled, but cropped rather than resized where that will do.
    Preview {
        rect: Rect,
        tabs: Option<TabBar>,
    },
    /// Under the pointer. Not resized, just cropped to this.
    Carried {
        rect: Rect,
    },
    Floating {
        rect: Rect,
    },
    /// Floating, size still up to the window. Not visible yet.
    Unsized,
    Maximized {
        rect: Rect,
    },
    Fullscreen {
        monitor: MonitorId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub id: WindowId,
    pub show: Show,
    pub outline: Outline,
}

/// Everything on screen. What isn't in here is hidden.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Scene {
    /// Bottom to top.
    pub windows: Vec<Placed>,
    /// A highlighted spot: where a drop lands, or what a swap swaps with.
    pub hint: Option<Rect>,
    pub focus: Option<WindowId>,
}

impl Scene {
    /// One line for the log, and for `dev/e2e.sh` to compare.
    pub fn describe(&self, name: impl Fn(WindowId) -> String) -> String {
        let at = |r: &Rect| format!("{},{} {}x{}", r.x, r.y, r.w, r.h);
        let mut parts: Vec<String> = self
            .windows
            .iter()
            .map(|p| {
                let (kind, rect, tabs) = match &p.show {
                    Show::Tiled { rect, tabs } => ("", at(rect), tabs.as_ref()),
                    Show::Preview { rect, tabs } => ("preview ", at(rect), tabs.as_ref()),
                    Show::Carried { rect } => ("carried ", at(rect), None),
                    Show::Floating { rect } => ("floating ", at(rect), None),
                    Show::Unsized => ("unsized", String::new(), None),
                    Show::Maximized { rect } => ("maximized ", at(rect), None),
                    Show::Fullscreen { .. } => ("fullscreen", String::new(), None),
                };
                let who = match tabs {
                    Some(bar) => {
                        let names: Vec<_> = bar.tabs.iter().map(|t| name(*t)).collect();
                        format!("[{}]", names.join(" "))
                    }
                    None => String::new(),
                };
                let star = match p.outline {
                    Outline::Focused => "*",
                    Outline::None => "",
                };
                format!("{}{star}{who} {kind}{rect}", name(p.id))
            })
            .collect();
        parts.sort();
        parts.extend(self.hint.map(|r| format!("hint {}", at(&r))));
        parts.push(match self.focus {
            Some(w) => format!("focus {}", name(w)),
            None => "focus nothing".into(),
        });
        parts.join(" | ")
    }
}

#[derive(Debug)]
pub struct Desk {
    settings: Settings,
    monitors: Vec<Monitor>,
    /// Index of the focused monitor. Valid as long as there are any.
    current: usize,
    /// Workspaces that have no monitor right now, because none has.
    homeless: Vec<Workspace>,
    hints: BTreeMap<WindowId, Hints>,
    mode: Mode,
    next_workspace: u32,
    /// Workspaces passed through on the way to another monitor go back to
    /// where they were. Forgotten when the modifiers are let go.
    wandered: Option<(MonitorId, WorkspaceId)>,
}

impl Desk {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            monitors: Vec::new(),
            current: 0,
            homeless: Vec::new(),
            hints: BTreeMap::new(),
            mode: Mode::Normal,
            next_workspace: 0,
            wandered: None,
        }
    }

    fn tidy(&mut self) {
        // The drag may have emptied the workspace it is over, or be about to
        // drop into it.
        if matches!(self.mode, Mode::Dragging { .. }) {
            return;
        }
        let next = &mut self.next_workspace;
        for m in &mut self.monitors {
            m.tidy(|| {
                *next += 1;
                Workspace::new(WorkspaceId(*next))
            });
        }
    }

    fn fresh_workspace(&mut self) -> Workspace {
        self.next_workspace += 1;
        Workspace::new(WorkspaceId(self.next_workspace))
    }

    fn workspaces_mut(&mut self) -> impl Iterator<Item = &mut Workspace> {
        self.monitors
            .iter_mut()
            .flat_map(|m| &mut m.workspaces)
            .chain(&mut self.homeless)
    }

    /// Monitor and workspace index of a window.
    fn locate(&self, w: WindowId) -> Option<(usize, usize)> {
        self.monitors.iter().enumerate().find_map(|(m, monitor)| {
            let i = monitor.workspaces.iter().position(|ws| ws.holds(w))?;
            Some((m, i))
        })
    }

    fn locate_workspace(&self, id: WorkspaceId) -> Option<(usize, usize)> {
        self.monitors
            .iter()
            .enumerate()
            .find_map(|(m, monitor)| Some((m, monitor.index_of(id)?)))
    }

    fn here(&mut self) -> Option<(&mut Workspace, Frame)> {
        let gaps = self.settings.gaps;
        let m = self.monitors.get_mut(self.current)?;
        let frame = m.frame(gaps);
        Some((m.active_mut(), frame))
    }

    // Monitors

    /// A monitor appeared, moved, or got other panels.
    pub fn set_monitor(&mut self, id: MonitorId, rect: Rect, area: Rect) {
        if let Some(m) = self.monitors.iter_mut().find(|m| m.id == id) {
            (m.rect, m.area) = (rect, area);
            return;
        }
        let mut workspaces = std::mem::take(&mut self.homeless);
        if workspaces.is_empty() {
            workspaces.push(self.fresh_workspace());
        }
        self.monitors.push(Monitor {
            id,
            rect,
            area,
            workspaces,
            active: 0,
        });
        self.tidy();
    }

    /// Its workspaces move to another monitor, or wait for one.
    pub fn remove_monitor(&mut self, id: MonitorId) {
        self.finish_pointer();
        let Some(i) = self.monitors.iter().position(|m| m.id == id) else {
            return;
        };
        let gone = self.monitors.remove(i);
        if self.current > i || self.current >= self.monitors.len() {
            self.current = self.current.saturating_sub(1);
        }
        let orphans = gone.workspaces.into_iter().filter(|w| !w.is_empty());
        match self.monitors.get_mut(self.current) {
            Some(m) => {
                let end = m.workspaces.len() - 1;
                m.workspaces.splice(end..end, orphans);
                if m.active >= end {
                    m.active = m.workspaces.len() - 1;
                }
            }
            None => self.homeless.extend(orphans),
        }
        self.tidy();
    }

    fn monitor_at(&self, p: Point) -> Option<usize> {
        self.monitors.iter().position(|m| m.rect.contains(p))
    }

    /// The nearest monitor that way that overlaps this one sideways.
    fn neighbour(&self, dir: Direction) -> Option<usize> {
        let from = self.monitors.get(self.current)?.rect;
        let distance = |to: Rect| match dir {
            Direction::Left => from.x - to.right(),
            Direction::Right => to.x - from.right(),
            Direction::Up => from.y - to.bottom(),
            Direction::Down => to.y - from.bottom(),
        };
        let overlaps = |to: Rect| match dir.axis() {
            Axis::Row => to.y < from.bottom() && from.y < to.bottom(),
            Axis::Column => to.x < from.right() && from.x < to.right(),
        };
        self.monitors
            .iter()
            .enumerate()
            .filter(|(_, m)| distance(m.rect) >= 0 && overlaps(m.rect))
            .min_by_key(|(_, m)| distance(m.rect))
            .map(|(i, _)| i)
    }

    // Windows

    pub fn open(&mut self, w: WindowId, hints: Hints) {
        self.hints.insert(w, hints);
        let gaps = self.settings.gaps;
        let beside_parent = hints.parent.and_then(|p| self.locate(p));
        if self.monitors.is_empty() {
            if self.homeless.is_empty() {
                let ws = self.fresh_workspace();
                self.homeless.push(ws);
            }
            let anywhere = Frame {
                area: Rect::new(0, 0, 1920, 1080),
                output: (1920, 1080),
                gaps,
            };
            Self::open_in(&mut self.homeless[0], w, &hints, &anywhere);
            return;
        }
        let (m, i) = beside_parent.unwrap_or((self.current, self.monitors[self.current].active));
        let monitor = &mut self.monitors[m];
        let frame = monitor.frame(gaps);
        Self::open_in(&mut monitor.workspaces[i], w, &hints, &frame);
        self.tidy();
    }

    fn open_in(ws: &mut Workspace, w: WindowId, hints: &Hints, frame: &Frame) {
        if !ws.tiles || hints.wants_to_float() {
            ws.float(w, FloatPlace::Unsized);
            return;
        }
        ws.cover.take_if(|c| c.kind == CoverKind::Maximized);
        let on_tiles = ws.layer() == Layer::Tiles;
        ws.tiling.map(w, on_tiles, frame);
        ws.last_layer = Layer::Tiles;
    }

    pub fn closed(&mut self, w: WindowId) {
        let involved = match &self.mode {
            Mode::Dragging { drag, .. } => {
                drag.window() == w || drag.lifted().is_some_and(|p| p.windows().contains(&w))
            }
            Mode::MovingFloat { window, .. } | Mode::ResizingFloat { window, .. } => *window == w,
            Mode::Swapping { .. } => true,
            Mode::Normal | Mode::Resizing { .. } | Mode::DraggingSplit { .. } => false,
        };
        if involved {
            self.finish_pointer();
            self.mode = Mode::Normal;
        }
        self.hints.remove(&w);
        for ws in self.workspaces_mut() {
            ws.remove(w);
        }
        self.tidy();
    }

    /// A window settled on a size. Floating ones get to choose theirs.
    pub fn sized(&mut self, w: WindowId, size: (i32, i32)) {
        for m in &mut self.monitors {
            let area = m.area;
            for f in m.workspaces.iter_mut().flat_map(|ws| &mut ws.floating) {
                if f.id != w {
                    continue;
                }
                if f.place == FloatPlace::Unsized {
                    f.place = FloatPlace::At(middle_of(area, size));
                }
            }
        }
    }

    /// Whether the window is on a workspace its monitor shows. One on a
    /// workspace sliding away is still drawn, and so still under the pointer,
    /// but it isn't there any more: taking the pointer's word for it would
    /// switch straight back to that workspace.
    fn shows(&self, w: WindowId) -> bool {
        self.locate(w)
            .is_some_and(|(m, i)| self.monitors[m].active == i)
    }

    /// Clicked, or hovered with focus-follows-pointer.
    pub fn focus(&mut self, w: WindowId) {
        if matches!(self.mode, Mode::Dragging { .. }) || !self.shows(w) {
            return;
        }
        if let Some((m, i)) = self.locate(w) {
            self.current = m;
            let monitor = &mut self.monitors[m];
            monitor.active = i;
            monitor.active_mut().focus(w);
            self.tidy();
        }
    }

    /// An empty monitor was clicked or pointed at.
    pub fn focus_monitor_at(&mut self, p: Point) {
        if let Some(m) = self.monitor_at(p) {
            self.current = m;
        }
    }

    pub fn is_empty_at(&self, p: Point) -> bool {
        self.monitor_at(p)
            .is_some_and(|m| self.monitors[m].active().is_empty())
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.monitors.get(self.current)?.active().focused()
    }

    /// Where the focus is, for the pointer to follow. With nothing focused,
    /// that is the whole monitor.
    pub fn focus_rect(&self) -> Option<Rect> {
        let m = self.monitors.get(self.current)?;
        let ws = m.active();
        let rect = match (ws.focused(), ws.layer()) {
            _ if ws.cover.is_some() => None,
            (Some(w), Layer::Floating) => {
                ws.floating
                    .iter()
                    .find(|f| f.id == w)
                    .and_then(|f| match f.place {
                        FloatPlace::At(r) => Some(r),
                        FloatPlace::Unsized => None,
                    })
            }
            _ => match ws.tiling.focus() {
                Some(focus) => ws
                    .tiling
                    .layout(&m.frame(self.settings.gaps))
                    .get(focus_key(&ws.tiling, focus)),
                None => None,
            },
        };
        Some(rect.unwrap_or(m.area))
    }

    // Keys

    /// Super went down or up.
    pub fn modifiers_changed(&mut self, super_down: bool) {
        for ws in self.workspaces_mut() {
            ws.tiling.modifiers_changed();
        }
        self.wandered = None;
        if !super_down {
            self.end_hold();
        }
    }

    /// The key that started a held mode, or Super, was let go.
    fn end_hold(&mut self) {
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Resizing { .. } => {}
            Mode::Swapping { workspace, swap } => {
                if let Some(ws) = self.workspaces_mut().find(|w| w.id == workspace) {
                    ws.tiling.commit_swap(swap);
                }
            }
            pointer_mode => self.mode = pointer_mode,
        }
    }

    pub fn released(&mut self, action: &Action) {
        match (action, &mut self.mode) {
            (Action::Resize(_), Mode::Resizing { .. }) | (Action::Swap, Mode::Swapping { .. }) => {
                self.end_hold()
            }
            (Action::Focus(dir) | Action::Move(dir), Mode::Resizing { held, .. }) => {
                held.take_if(|(d, _)| d == dir);
            }
            _ => {}
        }
    }

    /// An arrow is down in resize mode, so [`Desk::repeat`] has work to do.
    pub fn wants_repeat(&self) -> bool {
        matches!(self.mode, Mode::Resizing { held: Some(_), .. })
    }

    pub fn repeat(&mut self) {
        if let Mode::Resizing {
            grow,
            held: Some((dir, px)),
        } = &mut self.mode
        {
            *px = (*px + 2).min(RESIZE_MAX_PX);
            let (grow, dir, px) = (*grow, *dir, *px);
            self.resize(grow, dir, px);
        }
    }

    fn resize(&mut self, grow: Grow, dir: Direction, px: i32) {
        let Some((ws, frame)) = self.here() else {
            return;
        };
        if ws.cover.is_some() || ws.layer() == Layer::Floating {
            return;
        }
        // The arrow is the way an edge travels, so to shrink it has to be the
        // edge on the other side.
        let edge = match grow {
            Grow::Outwards => dir,
            Grow::Inwards => dir.opposite(),
        };
        ws.tiling.resize(edge, grow, px, &frame);
    }

    pub fn pressed(&mut self, action: &Action) -> Option<Effect> {
        match &mut self.mode {
            Mode::Resizing { grow, held } => match action {
                Action::Focus(dir) | Action::Move(dir) => {
                    *held = Some((*dir, RESIZE_FIRST_PX));
                    let (grow, dir) = (*grow, *dir);
                    self.resize(grow, dir, RESIZE_FIRST_PX);
                    return None;
                }
                Action::Resize(new) => {
                    *grow = *new;
                    return None;
                }
                _ => self.mode = Mode::Normal,
            },
            Mode::Swapping { workspace, swap } => {
                if let Action::Focus(dir) = action {
                    let (id, gaps) = (*workspace, self.settings.gaps);
                    if let Some(m) = self.monitors.iter_mut().find(|m| m.active().id == id) {
                        let frame = m.frame(gaps);
                        // Swapping stays on this workspace, so the edge is it.
                        let _ = m.active_mut().tiling.focus_for_swap(swap, *dir, &frame);
                    }
                }
                return None;
            }
            // Keys wait until the pointer is done.
            Mode::Dragging { .. }
            | Mode::MovingFloat { .. }
            | Mode::ResizingFloat { .. }
            | Mode::DraggingSplit { .. } => return None,
            Mode::Normal => {}
        }
        let effect = self.act(action);
        self.tidy();
        effect
    }

    fn act(&mut self, action: &Action) -> Option<Effect> {
        match action {
            Action::Focus(dir) => self.focus_direction(*dir),
            Action::Move(dir) => self.move_direction(*dir),
            Action::Workspace(target) => {
                if let Some(i) = self.resolve(*target) {
                    self.monitors[self.current].active = i;
                }
            }
            Action::MoveToWorkspace(target) => {
                let dir = match (target, self.settings.workspace_axis) {
                    (Target::Next, Axis::Column) => Some(Direction::Down),
                    (Target::Next, Axis::Row) => Some(Direction::Right),
                    (Target::Previous, Axis::Column) => Some(Direction::Up),
                    (Target::Previous, Axis::Row) => Some(Direction::Left),
                    (Target::Nth(_) | Target::Last, _) => None,
                };
                if let Some(i) = self.resolve(*target) {
                    self.send(self.current, i, dir);
                }
            }
            Action::Output(dir) => self.switch_output(*dir),
            Action::MoveToOutput(dir) => self.move_to_output(*dir),
            Action::Close => return self.focused().map(Effect::Close),
            Action::Spawn(command) => return Some(Effect::Spawn(command.clone())),
            Action::Exit => return Some(Effect::Exit),
            Action::Resize(grow) => {
                self.mode = Mode::Resizing {
                    grow: *grow,
                    held: None,
                };
            }
            Action::Maximize => self.toggle_cover(CoverKind::Maximized),
            Action::Fullscreen => self.toggle_cover(CoverKind::Fullscreen),
            Action::ToggleFloating => {
                if let Some(w) = self.focused() {
                    self.toggle_floating(w);
                }
            }
            Action::ToggleTiling => self.toggle_tiling(),
            Action::SelectOut
            | Action::SelectIn
            | Action::ToggleOrientation
            | Action::ToggleStacking
            | Action::Swap => self.act_on_tiles(action),
        }
        None
    }

    fn act_on_tiles(&mut self, action: &Action) {
        let Some((ws, frame)) = self.here() else {
            return;
        };
        if ws.cover.is_some() || ws.layer() == Layer::Floating {
            return;
        }
        match action {
            Action::SelectOut => ws.tiling.select_out(),
            Action::SelectIn => ws.tiling.select_in(),
            Action::ToggleOrientation => ws.tiling.toggle_orientation(),
            Action::ToggleStacking => ws.tiling.toggle_stack(&frame),
            Action::Swap => {
                if let Some(swap) = ws.tiling.start_swap() {
                    self.mode = Mode::Swapping {
                        workspace: ws.id,
                        swap,
                    };
                }
            }
            _ => {}
        }
    }

    fn resolve(&self, target: Target) -> Option<usize> {
        let m = self.monitors.get(self.current)?;
        let last = m.workspaces.len() - 1;
        match target {
            Target::Nth(i) => Some(i.min(last)),
            Target::Last => Some(last),
            Target::Next => Some(m.active + 1).filter(|i| *i <= last),
            Target::Previous => m.active.checked_sub(1),
        }
    }

    /// The workspace that way, if workspaces go that way.
    fn workspace_towards(&self, dir: Direction) -> Option<usize> {
        if dir.axis() != self.settings.workspace_axis {
            return None;
        }
        self.resolve(if dir.is_forward() {
            Target::Next
        } else {
            Target::Previous
        })
    }

    fn focus_direction(&mut self, dir: Direction) {
        let Some((ws, frame)) = self.here() else {
            return;
        };
        if ws.cover.is_none() {
            match ws.layer() {
                Layer::Floating => {
                    if let Some(w) = floating_towards(&ws.floating, dir) {
                        ws.focus(w);
                        return;
                    }
                }
                Layer::Tiles => {
                    if ws.tiling.focus_direction(dir, &frame) == Outcome::Handled {
                        return;
                    }
                }
            }
        }
        match self.workspace_towards(dir) {
            Some(i) => {
                self.wander();
                self.monitors[self.current].active = i;
            }
            None => self.switch_output(dir),
        }
    }

    fn move_direction(&mut self, dir: Direction) {
        let Some((ws, _)) = self.here() else { return };
        if ws.is_empty() {
            return;
        }
        if ws.cover.is_none()
            && ws.layer() == Layer::Tiles
            && ws.tiling.move_focused(dir) == Outcome::Handled
        {
            return;
        }
        match self.workspace_towards(dir) {
            Some(i) if !self.would_be_pointless(i) => {
                self.wander();
                self.send(self.current, i, Some(dir));
            }
            _ => self.move_to_output(dir),
        }
    }

    /// Taking everything there is to the empty workspace after this one: this
    /// one would disappear, and that one take its place.
    fn would_be_pointless(&self, to: usize) -> bool {
        let m = &self.monitors[self.current];
        let ws = m.active();
        let moving = match ws.focused() {
            Some(w) => ws.tiling.stack_of(w).map_or(1, |s| s.tabs().len()),
            None => ws.tiling.selected_windows().len(),
        };
        let all = ws.tiling.windows().len() + ws.floating.len();
        to == m.active + 1 && m.workspaces[to].is_empty() && moving == all
    }

    /// About to pass on to another workspace of this monitor. Only the first
    /// one of a press is where to go back to.
    fn wander(&mut self) {
        let m = &self.monitors[self.current];
        if self.wandered.is_none_or(|(monitor, _)| monitor != m.id) {
            self.wandered = Some((m.id, m.active().id));
        }
    }

    /// Leaving a monitor by way of its last workspace puts it back on the one
    /// it showed before.
    fn stop_wandering(&mut self) {
        let Some((monitor, workspace)) = self.wandered.take() else {
            return;
        };
        let current = self.current;
        // The pointer can have changed monitors in between. The one arrived at
        // stays as it is.
        if let Some((_, m)) = self
            .monitors
            .iter_mut()
            .enumerate()
            .find(|(i, m)| *i != current && m.id == monitor)
            && let Some(i) = m.index_of(workspace)
        {
            m.active = i;
        }
    }

    fn switch_output(&mut self, dir: Direction) {
        if let Some(to) = self.neighbour(dir) {
            self.current = to;
            self.stop_wandering();
        }
    }

    fn move_to_output(&mut self, dir: Direction) {
        if let Some(to) = self.neighbour(dir) {
            self.send(to, self.monitors[to].active, Some(dir));
            self.stop_wandering();
        }
    }

    /// Takes the focused thing to another workspace and goes along.
    fn send(&mut self, monitor: usize, workspace: usize, dir: Option<Direction>) {
        let from = &mut self.monitors[self.current];
        if (self.current, from.active) == (monitor, workspace) {
            return;
        }
        let Some(taken) = from.active_mut().take_focused() else {
            return;
        };
        let to = &mut self.monitors[monitor];
        let frame = to.frame(self.settings.gaps);
        to.active = workspace;
        let arrival = dir.map_or(Arrival::Fresh, Arrival::Moving);
        to.active_mut().put(taken, arrival, &frame);
        self.current = monitor;
    }

    fn toggle_cover(&mut self, kind: CoverKind) {
        if let Some(w) = self.focused() {
            let on = self.cover_of(w) != Some(kind);
            self.set_cover(w, kind, on);
        }
    }

    pub fn cover_of(&self, w: WindowId) -> Option<CoverKind> {
        let (m, i) = self.locate(w)?;
        self.monitors[m].workspaces[i]
            .cover
            .filter(|c| c.window == w)
            .map(|c| c.kind)
    }

    pub fn set_cover(&mut self, w: WindowId, kind: CoverKind, on: bool) {
        let Some((m, i)) = self.locate(w) else { return };
        let ws = &mut self.monitors[m].workspaces[i];
        if on {
            ws.focus(w);
            ws.cover = Some(Cover { window: w, kind });
        } else {
            ws.cover.take_if(|c| c.window == w && c.kind == kind);
        }
    }

    pub fn toggle_floating(&mut self, w: WindowId) {
        let gaps = self.settings.gaps;
        let Some((m, i)) = self.locate(w) else { return };
        let monitor = &mut self.monitors[m];
        let frame = monitor.frame(gaps);
        let ws = &mut monitor.workspaces[i];
        ws.cover.take_if(|c| c.window == w);
        if ws.is_floating(w) {
            if ws.tiles {
                ws.remove(w);
                ws.tiling.map(w, false, &frame);
                ws.last_layer = Layer::Tiles;
            }
        } else {
            ws.remove(w);
            ws.float(w, FloatPlace::At(centred(frame.area)));
        }
    }

    fn toggle_tiling(&mut self) {
        let hints = self.hints.clone();
        let Some((ws, frame)) = self.here() else {
            return;
        };
        ws.cover = None;
        ws.tiles = !ws.tiles;
        if ws.tiles {
            let all: Vec<_> = ws.floating.iter().map(|f| f.id).collect();
            for w in all {
                if !hints.get(&w).is_some_and(Hints::wants_to_float) {
                    ws.remove(w);
                    ws.tiling.map(w, false, &frame);
                    ws.last_layer = Layer::Tiles;
                }
            }
        } else {
            let focused = ws.focused();
            let layout = ws.tiling.layout(&frame);
            for w in ws.tiling.windows() {
                let key = match ws.tiling.stack_of(w) {
                    Some(s) => Key::Stack(s.id()),
                    None => Key::Window(w),
                };
                let rect = layout.get(key).unwrap_or_else(|| centred(frame.area));
                ws.float(w, FloatPlace::At(rect));
            }
            ws.tiling = Tiling::new();
            if let Some(w) = focused {
                ws.focus(w);
            }
        }
    }

    // Pointer

    /// A pointer operation is going on, so river has to feed us its motion.
    pub fn uses_pointer(&self) -> bool {
        match self.mode {
            Mode::Dragging { .. }
            | Mode::MovingFloat { .. }
            | Mode::ResizingFloat { .. }
            | Mode::DraggingSplit { .. } => true,
            Mode::Normal | Mode::Resizing { .. } | Mode::Swapping { .. } => false,
        }
    }

    /// Super+left on a window.
    pub fn start_move(&mut self, w: WindowId, pointer: Point) {
        if self.uses_pointer() || !self.shows(w) {
            return;
        }
        self.focus(w);
        let Some((m, i)) = self.locate(w) else { return };
        let ws = &mut self.monitors[m].workspaces[i];
        ws.cover = None;
        self.mode = match ws.floating.iter().find(|f| f.id == w).map(|f| f.place) {
            Some(FloatPlace::At(start)) => Mode::MovingFloat {
                window: w,
                start,
                origin: pointer,
            },
            Some(FloatPlace::Unsized) => return,
            None => match Drag::start(&ws.tiling, w) {
                Some(drag) => Mode::Dragging {
                    drag,
                    over: ws.id,
                    pointer,
                },
                None => return,
            },
        };
    }

    /// A tab pulled out of its bar.
    pub fn start_tab_drag(&mut self, w: WindowId, pointer: Point) {
        if self.uses_pointer() || !self.shows(w) {
            return;
        }
        let Some((m, i)) = self.locate(w) else { return };
        let ws = &mut self.monitors[m].workspaces[i];
        if let Some(drag) = Drag::start_tab(&mut ws.tiling, w) {
            self.mode = Mode::Dragging {
                drag,
                over: ws.id,
                pointer,
            };
        }
    }

    /// Super+right on a window, or an app asking to be resized. Without
    /// `edges`, the ones nearest the pointer move.
    pub fn start_resize(
        &mut self,
        w: WindowId,
        pointer: Point,
        edges: Option<(Option<Direction>, Option<Direction>)>,
    ) {
        if self.uses_pointer() || !self.shows(w) {
            return;
        }
        self.focus(w);
        let gaps = self.settings.gaps;
        let Some((m, i)) = self.locate(w) else { return };
        let frame = self.monitors[m].frame(gaps);
        let ws = &mut self.monitors[m].workspaces[i];
        if ws.cover.is_some() {
            return;
        }
        let nearest = |r: Rect| {
            let x = if pointer.x < r.x + r.w / 2 {
                Direction::Left
            } else {
                Direction::Right
            };
            let y = if pointer.y < r.y + r.h / 2 {
                Direction::Up
            } else {
                Direction::Down
            };
            (x, y)
        };
        if let Some(f) = ws.floating.iter().find(|f| f.id == w) {
            if let FloatPlace::At(start) = f.place {
                self.mode = Mode::ResizingFloat {
                    window: w,
                    start,
                    edges: nearest(start),
                    origin: pointer,
                };
            }
            return;
        }
        let key = match ws.tiling.stack_of(w) {
            Some(s) => Key::Stack(s.id()),
            None => Key::Window(w),
        };
        let Some(rect) = ws.tiling.layout(&frame).get(key) else {
            return;
        };
        let wanted: Vec<Direction> = match edges {
            Some((x, y)) => x.into_iter().chain(y).collect(),
            None => {
                let (x, y) = nearest(rect);
                vec![x, y]
            }
        };
        if let Some(split) = ws.tiling.start_split_drag(w, &wanted, &frame) {
            self.mode = Mode::DraggingSplit {
                workspace: ws.id,
                split,
                origin: pointer,
            };
        }
    }

    pub fn pointer_moved(&mut self, p: Point, now_ms: u64) {
        let target = self.monitor_at(p);
        match &mut self.mode {
            Mode::Normal | Mode::Resizing { .. } | Mode::Swapping { .. } => {}
            Mode::Dragging {
                drag,
                over,
                pointer,
            } => {
                *pointer = p;
                let Some(m) = target else { return };
                let now_over = self.monitors[m].active().id;
                if now_over != *over {
                    let left = *over;
                    *over = now_over;
                    let home = self
                        .monitors
                        .iter_mut()
                        .flat_map(|m| &mut m.workspaces)
                        .find(|w| w.id == left);
                    if let Some(home) = home {
                        drag.leave(&mut home.tiling);
                    }
                }
                self.current = m;
                let monitor = &mut self.monitors[m];
                let area = monitor.area;
                let ws = monitor.active_mut();
                if ws.tiles {
                    drag.motion(&mut ws.tiling, area, p, now_ms);
                }
            }
            Mode::MovingFloat {
                window,
                start,
                origin,
            } => {
                let (w, rect) = (
                    *window,
                    Rect::new(
                        start.x + p.x - origin.x,
                        start.y + p.y - origin.y,
                        start.w,
                        start.h,
                    ),
                );
                self.set_float(w, rect);
                if let Some(m) = target {
                    self.adopt_float(w, m);
                }
            }
            Mode::ResizingFloat {
                window,
                start,
                edges,
                origin,
            } => {
                let (dx, dy) = (p.x - origin.x, p.y - origin.y);
                let mut r = *start;
                r.w = match edges.0 {
                    Direction::Left => start.w - dx,
                    _ => start.w + dx,
                }
                .max(FLOAT_MIN);
                r.h = match edges.1 {
                    Direction::Up => start.h - dy,
                    _ => start.h + dy,
                }
                .max(FLOAT_MIN);
                if edges.0 == Direction::Left {
                    r.x = start.right() - r.w;
                }
                if edges.1 == Direction::Up {
                    r.y = start.bottom() - r.h;
                }
                let w = *window;
                self.set_float(w, r);
            }
            Mode::DraggingSplit {
                workspace,
                split,
                origin,
            } => {
                let delta = match split.axis() {
                    Axis::Row => p.x - origin.x,
                    Axis::Column => p.y - origin.y,
                };
                let ws = self
                    .monitors
                    .iter_mut()
                    .flat_map(|m| &mut m.workspaces)
                    .find(|w| w.id == *workspace);
                if let Some(ws) = ws {
                    ws.tiling.drag_split(split, delta);
                }
            }
        }
    }

    /// All buttons up.
    pub fn finish_pointer(&mut self) {
        if !self.uses_pointer() {
            return;
        }
        let gaps = self.settings.gaps;
        if let Mode::Dragging { drag, over, .. } = std::mem::replace(&mut self.mode, Mode::Normal) {
            let (m, i) = self
                .locate_workspace(over)
                .unwrap_or((self.current, self.monitors[self.current].active));
            let monitor = &mut self.monitors[m];
            let frame = monitor.frame(gaps);
            let ws = &mut monitor.workspaces[i];
            if ws.tiles || drag.is_in_slot() {
                ws.cover = None;
                drag.finish(&mut ws.tiling, &frame);
                ws.last_layer = Layer::Tiles;
            } else if let Some(piece) = drag.lifted() {
                for w in piece.windows() {
                    ws.float(w, FloatPlace::At(centred(frame.area)));
                }
            }
        }
        self.tidy();
    }

    fn set_float(&mut self, w: WindowId, rect: Rect) {
        for f in self.workspaces_mut().flat_map(|ws| &mut ws.floating) {
            if f.id == w {
                f.place = FloatPlace::At(rect);
            }
        }
    }

    /// A floating window belongs to the monitor the pointer has it on.
    fn adopt_float(&mut self, w: WindowId, m: usize) {
        let Some((from, i)) = self.locate(w) else {
            return;
        };
        if from == m {
            return;
        }
        let ws = &mut self.monitors[from].workspaces[i];
        if let Some(at) = ws.floating.iter().position(|f| f.id == w) {
            let f = ws.floating.remove(at);
            self.monitors[m].active_mut().float(f.id, f.place);
            self.current = m;
        }
    }

    // Panels

    /// Monitor by monitor, in order.
    pub fn workspaces(&self) -> Vec<WorkspaceInfo> {
        let of = |m: &Monitor| {
            let (monitor, active) = (m.id, m.active().id);
            (0..)
                .zip(&m.workspaces)
                .map(|(index, ws)| WorkspaceInfo {
                    id: ws.id,
                    monitor,
                    index,
                    active: ws.id == active,
                })
                .collect::<Vec<_>>()
        };
        self.monitors.iter().flat_map(of).collect()
    }

    /// Clicked in a panel.
    pub fn activate_workspace(&mut self, id: WorkspaceId) {
        if matches!(self.mode, Mode::Normal)
            && let Some((m, i)) = self.locate_workspace(id)
        {
            self.wandered = None;
            self.current = m;
            self.monitors[m].active = i;
            self.tidy();
        }
    }

    // Out

    pub fn scene(&self) -> Scene {
        let mut scene = Scene {
            focus: self.focused(),
            ..Scene::default()
        };
        for (i, m) in self.monitors.iter().enumerate() {
            self.show_monitor(m, i == self.current, &mut scene);
        }
        if let Mode::Dragging { drag, pointer, .. } = &self.mode {
            let shown = match drag.lifted() {
                Some(piece) => piece.front().unwrap_or(drag.window()),
                None => drag.window(),
            };
            scene.focus = Some(shown);
            scene.windows.retain(|p| p.id != shown);
            let (w, h) = CARRIED;
            scene.windows.push(Placed {
                id: shown,
                show: Show::Carried {
                    rect: Rect::new(pointer.x - w / 2, pointer.y - 16, w, h),
                },
                outline: Outline::Focused,
            });
        }
        scene
    }

    fn show_monitor(&self, m: &Monitor, is_current: bool, scene: &mut Scene) {
        let ws = m.active();
        if let Some(Cover {
            window,
            kind: CoverKind::Fullscreen,
        }) = ws.cover
        {
            scene.windows.push(Placed {
                id: window,
                show: Show::Fullscreen { monitor: m.id },
                outline: Outline::None,
            });
            return;
        }

        let preview = match &self.mode {
            Mode::Dragging { drag, over, .. } if *over == ws.id => {
                Some(drag.preview(&ws.tiling, m.area))
            }
            _ => None,
        };
        let frame = m.frame(self.settings.gaps);
        let layout = match &preview {
            Some(p) => p.layout.clone(),
            None => ws.tiling.layout(&frame),
        };
        if let Some(p) = &preview {
            scene.hint = p.hint;
        }
        if let Mode::Swapping { workspace, swap } = &self.mode
            && *workspace == ws.id
            && let Some(focus) = ws.tiling.focus()
            && !swap.is_source(focus)
        {
            scene.hint = layout.get(focus_key(&ws.tiling, focus));
        }

        // While dragging, the outline belongs to what is being dragged.
        let on_tiles = !matches!(self.mode, Mode::Dragging { .. })
            && is_current
            && ws.layer() == Layer::Tiles
            && ws.cover.is_none();
        let selected = if on_tiles {
            ws.tiling.selected_windows()
        } else {
            Vec::new()
        };
        let border = self.settings.border;
        for (key, slot) in layout.iter() {
            let (id, tabs) = match key {
                Key::Group(_) => continue,
                Key::Window(w) => (w, None),
                Key::Stack(id) => match ws.tiling.stack(id) {
                    Some(s) => (s.active(), Some(s)),
                    None => continue,
                },
            };
            // The dragged window's placeholder isn't in the real tree.
            if !ws.tiling.contains(id) {
                continue;
            }
            let outline = if selected.contains(&id) {
                Outline::Focused
            } else {
                Outline::None
            };
            let inside = slot.inset(border);
            let tabs = tabs.map(|s| TabBar {
                rect: Rect::new(inside.x, inside.y, inside.w, TAB_HEIGHT),
                tabs: s.tabs().to_vec(),
                active: s.active_index(),
                focused: outline == Outline::Focused,
            });
            let rect = match &tabs {
                Some(_) => inside.trim(Sides {
                    up: TAB_HEIGHT,
                    ..Sides::default()
                }),
                None => inside,
            };
            scene.windows.push(Placed {
                id,
                show: if preview.is_some() {
                    Show::Preview { rect, tabs }
                } else {
                    Show::Tiled { rect, tabs }
                },
                outline,
            });
        }
        for f in &ws.floating {
            scene.windows.push(Placed {
                id: f.id,
                show: match f.place {
                    FloatPlace::At(rect) => Show::Floating { rect },
                    FloatPlace::Unsized => Show::Unsized,
                },
                outline: if scene.focus == Some(f.id) {
                    Outline::Focused
                } else {
                    Outline::None
                },
            });
        }
        if let Some(Cover { window, .. }) = ws.cover {
            scene.windows.retain(|p| p.id != window);
            scene.windows.push(Placed {
                id: window,
                show: Show::Maximized { rect: m.area },
                outline: Outline::None,
            });
        }
    }
}

fn centred(area: Rect) -> Rect {
    middle_of(area, (area.w * 3 / 5, area.h * 3 / 5))
}

/// Never with its top off the screen, however tall it is.
fn middle_of(area: Rect, (w, h): (i32, i32)) -> Rect {
    Rect::new(
        area.x + (area.w - w) / 2,
        area.y + ((area.h - h) / 2).max(0),
        w,
        h,
    )
}

fn focus_key(tiling: &Tiling<WindowId>, focus: &Focus<WindowId>) -> Key<WindowId> {
    match focus {
        Focus::Window(w) => match tiling.stack_of(*w) {
            Some(s) => Key::Stack(s.id()),
            None => Key::Window(*w),
        },
        Focus::Stack(id) => Key::Stack(*id),
        Focus::Group { id, .. } => Key::Group(*id),
    }
}

/// §12: only the top-left corners count, and only along the direction.
/// The focused window is the last one.
fn floating_towards(floating: &[Floating], dir: Direction) -> Option<WindowId> {
    let corner = |f: &Floating| match f.place {
        FloatPlace::At(r) if dir.axis() == Axis::Row => Some(r.x),
        FloatPlace::At(r) => Some(r.y),
        FloatPlace::Unsized => None,
    };
    let (focused, others) = floating.split_last()?;
    let from = corner(focused)?;
    let candidates = others.iter().filter_map(|f| Some((f.id, corner(f)?)));
    let nearest = if dir.is_forward() {
        // Of equally near ones COSMIC takes the last this way, and the first
        // the other way.
        candidates
            .rev()
            .filter(|(_, at)| *at > from)
            .min_by_key(|(_, at)| at - from)
    } else {
        candidates
            .filter(|(_, at)| *at <= from)
            .min_by_key(|(_, at)| match from - at {
                0 => i32::MAX,
                distance => distance,
            })
    };
    nearest.map(|(id, _)| id)
}

#[cfg(test)]
mod tests;
