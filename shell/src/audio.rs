//! Volume and brightness, from keys and the wheel, and what pops up then.

use std::{
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use amane::{
    Animation, Audio, Brightness, Center, Color, Horizontal, Layer, LayerWindow, Margin, Monitor,
    Rectangle, Row, Service, Shadow, Text, Vertical, children,
};

use crate::{
    config::theme,
    desktop::Desktop,
    ui::{self, glyph},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Volume,
    Microphone,
    Brightness,
}

pub struct Osd {
    level: Level,
    /// Counts up, so only the last one's timer hides it.
    shows: u32,
    fade: Animation,
}

impl Service for Osd {
    fn new() -> Self {
        Self {
            level: Level::Volume,
            shows: 0,
            fade: ui::fade(),
        }
    }

    fn listen() {}
}

impl Osd {
    fn show(level: Level) {
        let mut osd = Self::write();
        osd.level = level;
        osd.shows += 1;
        osd.fade.to(1.0);
        let shows = osd.shows;
        drop(osd);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(1500));
            if Self::read().shows == shows {
                Self::write().fade.to(0.0);
            }
        });
    }
}

impl Level {
    fn percent(self) -> u8 {
        match self {
            Self::Volume => Audio::read().volume(),
            Self::Microphone => Audio::read().microphone_volume(),
            Self::Brightness => Brightness::read().percent(),
        }
    }

    pub fn muted(self) -> bool {
        match self {
            Self::Volume => Audio::read().muted(),
            Self::Microphone => Audio::read().microphone_muted(),
            Self::Brightness => false,
        }
    }

    pub fn glyph(self) -> char {
        match (self, self.muted()) {
            (Self::Volume, true) => glyph::VOLUME_OFF,
            (Self::Volume, false) if self.percent() < 35 => glyph::VOLUME_LOW,
            (Self::Volume, false) => glyph::VOLUME,
            (Self::Microphone, true) => glyph::MIC_OFF,
            (Self::Microphone, false) => glyph::MIC,
            (Self::Brightness, _) => glyph::BRIGHTNESS,
        }
    }

    pub fn set(self, percent: u8) {
        match self {
            Self::Volume => Audio::set_volume(percent),
            Self::Microphone => Audio::set_microphone_volume(percent),
            Self::Brightness => Brightness::set(percent),
        }
    }

    /// One step up or down.
    pub fn nudge(self, by: f32) {
        // The sound server reports back late, and quick presses would count
        // from the same old number.
        static LAST: Mutex<Option<(Level, u8, Instant)>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
        let from = match *last {
            Some((level, percent, at))
                if level == self && at.elapsed() < Duration::from_millis(500) =>
            {
                percent
            }
            _ => self.percent(),
        };
        let to = ui::step(from, by);
        *last = Some((self, to, Instant::now()));
        self.set(to);
        Osd::show(self);
    }

    pub fn toggle_mute(self) {
        match self {
            Self::Volume => Audio::toggle_mute(),
            Self::Microphone => Audio::toggle_microphone_mute(),
            Self::Brightness => return,
        }
        Osd::show(self);
    }
}

pub fn osd(monitor: &Monitor) -> LayerWindow {
    let osd = Osd::read();
    let fade = osd.fade.value();
    let level = osd.level;
    let percent = level.percent();
    let theme = theme();
    let color = if level.muted() {
        theme.outline.0
    } else {
        theme.accent.0
    };

    LayerWindow::new()
        .width(320.0)
        .height(100.0)
        .anchor_vertical(Vertical::Bottom)
        .anchor_horizontal(Horizontal::Middle)
        .margin(Margin {
            bottom: 60,
            ..Margin::default()
        })
        .layer(Layer::Overlay)
        .namespace("tezzeret-osd")
        .click_through()
        .visible(fade > 0.0 && Desktop::read().is_current(&monitor.name))
        .child(
            ui::fill_parent().align_child(Center, Center).child(
                Rectangle::new()
                    .width(280.0)
                    .height(52.0)
                    .radius(amane::Full)
                    .fill(theme.surface.alpha(theme.opacity.max(0.9)))
                    .border(1.0, theme.outline.0)
                    .shadow(
                        Shadow::drop(Color::BLACK)
                            .blur(16.0)
                            .offset(0.0, 4.0)
                            .opacity(0.4),
                    )
                    .opacity(fade)
                    .align_child(Center, Center)
                    .child(
                        Row::new(children![
                            ui::space(22.0, 22.0)
                                .align_child(Center, Center)
                                .child(ui::icon(level.glyph(), 20.0, theme.text.0)),
                            ui::bar(170.0, 8.0, f32::from(percent) / 100.0, color),
                            ui::space(32.0, 18.0).align_child(amane::End, Center).child(
                                Text::new(percent.to_string())
                                    .size(14.0)
                                    .color(theme.text.0)
                            ),
                        ])
                        .gap(12.0)
                        .align(Center),
                    ),
            ),
        )
}
