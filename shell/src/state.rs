//! What's open, and the clock.

use std::time::Duration;

use amane::{Animation, Monitor, Service, TextInput};
use jiff::{Zoned, civil::Date};

use crate::{desktop::Desktop, list::List, tray::Tray, ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Launcher,
    Emoji,
    Clipboard,
    Session,
    TrayMenu,
    Control(Tab),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Home,
    Audio,
    System,
    Network,
    Bluetooth,
    Calendar,
    Notifications,
}

pub struct Panels {
    /// Stays set while it fades out.
    shown: Option<Panel>,
    open: bool,
    /// The monitor it was clicked on; opened with a key, it's the focused one.
    monitor: Option<String>,
    fade: Animation,
    pub query: String,
    pub list: List,
    /// Months away from this one.
    pub month: i32,
}

/// The search box; one, as only one panel is open at a time.
pub const SEARCH: &str = "search";

impl Service for Panels {
    fn new() -> Self {
        Self {
            shown: None,
            open: false,
            monitor: None,
            fade: ui::fade(),
            query: String::new(),
            list: List::default(),
            month: 0,
        }
    }

    fn listen() {}
}

impl Panels {
    pub fn toggle(panel: Panel, monitor: Option<String>) {
        let mut panels = Self::write();
        if panels.open && panels.shown == Some(panel) {
            panels.shut();
        } else {
            let switching_tabs = panels.open
                && matches!(
                    (panels.shown, panel),
                    (Some(Panel::Control(_)), Panel::Control(_))
                );
            panels.shown = Some(panel);
            panels.open = true;
            panels.query.clear();
            panels.list = List::default();
            panels.month = 0;
            if !switching_tabs {
                panels.monitor = monitor;
            }
            panels.fade.to(1.0);
            drop(panels);
            TextInput::set_text(SEARCH, "");
        }
    }

    /// Another tab of the control center, which stays where it is.
    pub fn go_to(tab: Tab) {
        let mut panels = Self::write();
        panels.shown = Some(Panel::Control(tab));
        panels.month = 0;
    }

    pub fn close() {
        Self::write().shut();
    }

    fn shut(&mut self) {
        self.open = false;
        self.fade.to(0.0);
    }

    pub fn search(query: String) {
        let mut panels = Self::write();
        panels.query = query;
        panels.list = List::default();
    }

    /// Whether it takes the keyboard.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The panel on this monitor and how far it has faded in.
    pub fn on(&self, monitor: &Monitor) -> Option<(Panel, f32)> {
        let here = match &self.monitor {
            Some(name) => *name == monitor.name,
            None => Desktop::read().is_current(&monitor.name),
        };
        let fade = self.fade.value();
        let panel = self.shown.filter(|_| here && (self.open || fade > 0.0))?;
        // Its app may have quit.
        let gone = panel == Panel::TrayMenu && Tray::read().menu().is_none();
        (!gone).then_some((panel, fade))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarMode {
    Shown,
    /// Comes out when the pointer touches the edge.
    AutoHide,
    Hidden,
}

pub struct Bar {
    pub mode: BarMode,
    /// 1 is all the way out.
    pub slide: Animation,
}

impl Service for Bar {
    fn new() -> Self {
        Self {
            mode: BarMode::Shown,
            slide: Animation::new(1.0),
        }
    }

    fn listen() {}
}

impl Bar {
    pub fn toggle(mode: BarMode) {
        let mut bar = Self::write();
        bar.mode = if bar.mode == mode {
            BarMode::Shown
        } else {
            mode
        };
        let out = if bar.mode == BarMode::AutoHide {
            0.0
        } else {
            1.0
        };
        bar.slide.to(out);
    }

    pub fn hover(inside: bool) {
        if Self::read().mode == BarMode::AutoHide {
            Self::write().slide.to(if inside { 1.0 } else { 0.0 });
        }
    }
}

pub struct Clock(pub Zoned);

impl Service for Clock {
    fn new() -> Self {
        Self(Zoned::now())
    }

    fn interval() -> Duration {
        Duration::from_secs(1)
    }

    fn update(&mut self) -> bool {
        let now = Zoned::now();
        let changed = (now.minute(), now.date()) != (self.0.minute(), self.0.date());
        self.0 = now;
        changed
    }
}

impl Clock {
    pub fn today(&self) -> Date {
        self.0.date()
    }

    pub fn format(&self, how: &str) -> String {
        self.0.strftime(how).to_string()
    }
}

/// Notifications keep coming in, they just don't pop up.
#[derive(Default)]
pub struct DoNotDisturb(pub bool);

impl Service for DoNotDisturb {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

impl DoNotDisturb {
    pub fn toggle() {
        let mut dnd = Self::write();
        dnd.0 = !dnd.0;
    }
}
