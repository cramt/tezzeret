//! The pieces everything else is made of.

use std::path::Path;

use amane::{
    Align, Animation, Button, Center, Color, Column, Image, Parent, Pointer, Rectangle, Row,
    Service, Shadow, Size, Start, Text, Weight, Widget, children,
};

use crate::config::theme;

/// Material Design glyphs, as the Nerd Fonts have them.
pub mod glyph {
    pub const SEARCH: char = '\u{f0349}';
    pub const GAUGE: char = '\u{f04c5}';
    pub const MUSIC: char = '\u{f075a}';
    pub const MUSIC_OFF: char = '\u{f075b}';
    pub const PLAY: char = '\u{f040a}';
    pub const PAUSE: char = '\u{f03e4}';
    pub const NEXT: char = '\u{f04ad}';
    pub const PREVIOUS: char = '\u{f04ae}';
    pub const VOLUME: char = '\u{f057e}';
    pub const VOLUME_LOW: char = '\u{f0580}';
    pub const VOLUME_OFF: char = '\u{f0581}';
    pub const MIC: char = '\u{f036c}';
    pub const MIC_OFF: char = '\u{f036d}';
    pub const BRIGHTNESS: char = '\u{f00df}';
    pub const BLUETOOTH: char = '\u{f00af}';
    pub const BLUETOOTH_OFF: char = '\u{f00b2}';
    pub const WIFI: char = '\u{f05a9}';
    pub const WIFI_OFF: char = '\u{f05aa}';
    pub const ETHERNET: char = '\u{f0200}';
    pub const BATTERY: char = '\u{f0079}';
    pub const CHARGING: char = '\u{f0084}';
    pub const BELL: char = '\u{f009a}';
    pub const BELL_OFF: char = '\u{f009b}';
    pub const POWER: char = '\u{f0425}';
    pub const LOCK: char = '\u{f033e}';
    pub const RESTART: char = '\u{f0709}';
    pub const LOGOUT: char = '\u{f0343}';
    pub const SLEEP: char = '\u{f04b2}';
    pub const HOME: char = '\u{f02dc}';
    pub const CALENDAR: char = '\u{f00ed}';
    pub const CLOSE: char = '\u{f0156}';
    pub const LEFT: char = '\u{f0141}';
    pub const RIGHT: char = '\u{f0142}';
    pub const CHECK: char = '\u{f012c}';
    pub const IMAGE: char = '\u{f02e9}';
    pub const DELETE: char = '\u{f01b4}';
    pub const TUNE: char = '\u{f062e}';
    pub const WINDOW: char = '\u{f0614}';
}

pub type Children = Vec<Box<dyn Widget>>;

/// What the pointer is over, so it can light up.
#[derive(Default)]
struct Hover(Option<String>);

impl Service for Hover {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

fn hovered(id: &str) -> bool {
    Hover::read().0.as_deref() == Some(id)
}

fn hover(id: &str) -> impl Fn(bool) + 'static {
    let id = id.to_owned();
    move |inside| {
        let mut hover = Hover::write();
        if inside {
            hover.0 = Some(id.clone());
        } else if hover.0.as_ref() == Some(&id) {
            hover.0 = None;
        }
    }
}

pub fn text(content: impl Into<String>) -> Text {
    Text::new(content).size(14.0).color(theme().text.0)
}

pub fn small(content: impl Into<String>) -> Text {
    Text::new(content).size(12.0).color(theme().muted.0)
}

pub fn title(content: impl Into<String>) -> Text {
    Text::new(content)
        .size(16.0)
        .weight(Weight::Bold)
        .color(theme().accent.0)
}

pub fn icon(glyph: char, size: f32, color: Color) -> Text {
    Text::new(glyph)
        .font(&theme().icon_font)
        .size(size)
        .color(color)
        .tight()
}

/// A picture, or a glyph when there is none.
pub fn picture(path: Option<&Path>, size: f32, instead: char) -> Rectangle {
    let frame = Rectangle::new()
        .width(size)
        .height(size)
        .align_child(Center, Center);
    match path {
        // Kept small in memory, sharp up to a scale of 2.
        Some(path) => {
            let pixels = (size * 2.0) as u32;
            frame.fill(Image::contain(path).thumbnail(pixels, pixels))
        }
        None => frame.child(icon(instead, size * 0.8, theme().muted.0)),
    }
}

/// Takes up room and draws nothing.
pub fn space(width: impl Into<Size>, height: impl Into<Size>) -> Rectangle {
    Rectangle::new().width(width).height(height)
}

/// Something to click, lit up under the pointer. `id` tells it apart.
pub fn button(
    id: &str,
    width: impl Into<Size>,
    height: impl Into<Size>,
    on: bool,
    click: impl Fn(Button) + 'static,
) -> Rectangle {
    let theme = theme();
    let fill = match (on, hovered(id)) {
        (true, _) => theme.accent.0,
        (false, true) => theme.raised.0,
        (false, false) => Color::TRANSPARENT,
    };
    Rectangle::new()
        .width(width)
        .height(height)
        .radius(8.0)
        .fill(fill)
        .cursor(Pointer)
        .on_hover(hover(id))
        .on_click(click)
        .align_child(Center, Center)
}

pub fn icon_button(id: &str, glyph: char, on: bool, click: impl Fn(Button) + 'static) -> Rectangle {
    let color = if on {
        theme().on_accent.0
    } else {
        theme().text.0
    };
    button(id, 32.0, 32.0, on, click).child(icon(glyph, 16.0, color))
}

/// The raised boxes inside panels.
pub fn card(width: impl Into<Size>, height: impl Into<Size>) -> Rectangle {
    let theme = theme();
    Rectangle::new()
        .width(width)
        .height(height)
        .radius(10.0)
        .fill(theme.raised.alpha(0.45))
        .border(1.0, theme.outline.alpha(0.6))
        .padding(14.0)
}

/// The box a panel is in. Clicks on it don't reach what's behind.
pub fn surface(width: f32, height: f32) -> Rectangle {
    let theme = theme();
    Rectangle::new()
        .width(width)
        .height(height)
        .radius(12.0)
        .fill(theme.surface.0)
        .border(1.0, theme.outline.0)
        .shadow(
            Shadow::drop(Color::BLACK)
                .blur(24.0)
                .offset(0.0, 6.0)
                .opacity(0.5),
        )
        .on_click(|_| {})
}

/// Drag, click or scroll to set, 0 to 100.
pub fn slider(width: f32, percent: u8, set: impl Fn(u8) + Clone + 'static) -> Rectangle {
    let theme = theme();
    let share = f32::from(percent.min(100)) / 100.0;
    let scroll = set.clone();
    Rectangle::new()
        .width(width)
        .height(20.0)
        .cursor(Pointer)
        .on_drag(move |at| set((at.x / width * 100.0).clamp(0.0, 100.0).round() as u8))
        .on_scroll(move |by| scroll(step(percent, -by.y)))
        .align_child(Start, Center)
        .child(bar(width, 8.0, share, theme.accent.0))
}

pub fn bar(width: f32, height: f32, share: f32, color: Color) -> Rectangle {
    Rectangle::new()
        .width(width)
        .height(height)
        .radius(amane::Full)
        .fill(theme().outline.alpha(0.5))
        .align_child(Start, Start)
        .child(
            Rectangle::new()
                .width((width * share.clamp(0.0, 1.0)).max(height))
                .height(height)
                .radius(amane::Full)
                .fill(color),
        )
}

/// 5 % up or down, for a wheel or a key.
pub fn step(percent: u8, by: f32) -> u8 {
    let step = if by > 0.0 { 5 } else { -5 };
    (i32::from(percent) + step).clamp(0, 100) as u8
}

/// An icon, two lines, and something at the end.
pub fn row(
    id: &str,
    width: f32,
    selected: bool,
    lead: impl Widget + 'static,
    (name, detail): (&str, Option<&str>),
    click: impl Fn(Button) + 'static,
) -> Rectangle {
    let theme = theme();
    let mut lines = children![text(name).elide()];
    if let Some(detail) = detail.filter(|d| !d.is_empty()) {
        lines.push(Box::new(small(detail).elide()));
    }
    let lit = selected || hovered(id);
    let fill = if lit {
        theme.raised.alpha(0.7)
    } else {
        Color::TRANSPARENT
    };
    let edge = if selected {
        theme.accent.0
    } else {
        Color::TRANSPARENT
    };
    Rectangle::new()
        .width(width)
        .height(ROW)
        .radius(8.0)
        .fill(fill)
        .border(2.0, edge)
        .padding(amane::Padding {
            top: 4.0,
            right: 12.0,
            bottom: 4.0,
            left: 8.0,
        })
        .cursor(Pointer)
        .on_hover(hover(id))
        .on_click(click)
        .align_child(Start, Center)
        .child(
            Row::new(children![
                lead,
                Column::new(lines)
                    .gap(1.0)
                    .width(width - 80.0)
                    .align(Align::Start),
            ])
            .gap(12.0)
            .align(Center),
        )
}

pub const ROW: f32 = 48.0;

/// Goes from 0 to 1 and back as something opens and closes.
pub fn fade() -> Animation {
    Animation::new(0.0).duration(std::time::Duration::from_millis(160))
}

/// All of the parent, for lining something up in it.
pub fn fill_parent() -> Rectangle {
    Rectangle::new().width(Parent).height(Parent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_stay_in_range() {
        assert_eq!([step(98, 1.0), step(3, -1.0), step(50, 1.0)], [100, 0, 55]);
    }
}
