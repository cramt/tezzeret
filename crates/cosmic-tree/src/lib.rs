//! COSMIC's window tiling as a plain data structure.
//!
//! This crate knows nothing about Wayland, rendering or input. You tell it
//! that a window opened or that Super+Shift+Right was pressed; it changes a
//! tree and tells you which rectangle every window belongs in. Windows are
//! whatever `Copy + Eq` type you use to name them.
//!
//! ```
//! use cosmic_tree::{Direction, Frame, Gaps, Key, Outcome, Rect, Tiling};
//!
//! let frame = Frame {
//!     area: Rect::new(0, 0, 1920, 1080),
//!     output: (1920, 1080),
//!     gaps: Gaps::default(),
//! };
//! let mut tiling = Tiling::new();
//! tiling.map("editor", true, &frame);
//! tiling.map("terminal", true, &frame);
//! assert_eq!(
//!     tiling.layout(&frame).get(Key::Window("terminal")),
//!     Some(Rect::new(960, 0, 960, 1080)),
//! );
//!
//! // Terminal is on the right already, so this one leaves the workspace.
//! assert_eq!(tiling.move_focused(Direction::Right), Outcome::Edge);
//! ```
//!
//! What it does is cosmic-comp's behaviour as written down case by case in
//! `docs/cosmic-tiling-rules.md`, quirks included.

#![forbid(unsafe_code)]

mod drag;
mod geometry;
mod tiling;
mod tree;

pub use drag::{Drag, Preview, Zone};
pub use geometry::{Axis, Direction, Frame, Gaps, Point, Rect, Sides};
pub use tiling::{Arrival, Detached, Focus, Grow, Outcome, SplitDrag, Swap, Tiling};
pub use tree::{Group, GroupId, Key, Layout, Node, Stack, StackId};
