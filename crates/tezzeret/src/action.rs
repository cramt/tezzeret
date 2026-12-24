//! Everything a key can do, and how it is written in the config.

use std::{fmt, str::FromStr};

use cosmic_tree::{Direction, Grow};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Focus(Direction),
    SelectOut,
    SelectIn,
    Move(Direction),
    Workspace(Target),
    MoveToWorkspace(Target),
    Output(Direction),
    MoveToOutput(Direction),
    ToggleOrientation,
    ToggleStacking,
    ToggleTiling,
    ToggleFloating,
    /// Held: arrows pick what to swap with, letting go swaps.
    Swap,
    /// Held: arrows move the edges.
    Resize(Grow),
    Maximize,
    Fullscreen,
    Close,
    Spawn(String),
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Counted from 0.
    Nth(usize),
    Last,
    Next,
    Previous,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownAction(String);

impl fmt::Display for UnknownAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown action {:?}", self.0)
    }
}

impl std::error::Error for UnknownAction {}

fn direction(s: &str) -> Option<Direction> {
    Some(match s {
        "left" => Direction::Left,
        "right" => Direction::Right,
        "up" => Direction::Up,
        "down" => Direction::Down,
        _ => return None,
    })
}

fn target(s: &str) -> Option<Target> {
    Some(match s {
        "last" => Target::Last,
        "next" => Target::Next,
        "previous" => Target::Previous,
        n => Target::Nth(n.parse::<usize>().ok()?.checked_sub(1)?),
    })
}

impl FromStr for Action {
    type Err = UnknownAction;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let s = s.trim();
        let (verb, arg) = s
            .split_once(char::is_whitespace)
            .map_or((s, ""), |(verb, arg)| (verb, arg.trim()));
        let action = match (verb, arg) {
            ("focus", "out") => Some(Action::SelectOut),
            ("focus", "in") => Some(Action::SelectIn),
            ("focus", d) => direction(d).map(Action::Focus),
            ("move", d) => direction(d).map(Action::Move),
            ("workspace", t) => target(t).map(Action::Workspace),
            ("move-to-workspace", t) => target(t).map(Action::MoveToWorkspace),
            ("output", d) => direction(d).map(Action::Output),
            ("move-to-output", d) => direction(d).map(Action::MoveToOutput),
            ("resize", "outwards") => Some(Action::Resize(Grow::Outwards)),
            ("resize", "inwards") => Some(Action::Resize(Grow::Inwards)),
            ("spawn", cmd) if !cmd.is_empty() => Some(Action::Spawn(cmd.into())),
            ("toggle-orientation", "") => Some(Action::ToggleOrientation),
            ("toggle-stacking", "") => Some(Action::ToggleStacking),
            ("toggle-tiling", "") => Some(Action::ToggleTiling),
            ("toggle-floating", "") => Some(Action::ToggleFloating),
            ("swap", "") => Some(Action::Swap),
            ("maximize", "") => Some(Action::Maximize),
            ("fullscreen", "") => Some(Action::Fullscreen),
            ("close", "") => Some(Action::Close),
            ("exit", "") => Some(Action::Exit),
            _ => None,
        };
        action.ok_or_else(|| UnknownAction(s.into()))
    }
}
