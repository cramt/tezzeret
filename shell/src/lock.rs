//! The lock screen. PAM checks the password; `Lock` is Amane's.

use amane::{
    Center, Color, Column, Image, LayerWindow, Lock, Monitor, Padding, Rectangle, Row, Service,
    Start, Text, TextInput, Weight, children,
};

use crate::{
    config::{config, theme},
    state::Clock,
    system::System,
    ui::{self, glyph},
};

const PASSWORD: &str = "password";

pub fn start() {
    // Whatever was typed when it last locked.
    TextInput::set_text(PASSWORD, "");
    Lock::start();
}

pub fn view(_: &Monitor) -> LayerWindow {
    let theme = theme();
    let clock = Clock::read();
    let (checking, failed) = {
        let lock = Lock::read();
        (lock.checking(), lock.failed())
    };
    let status = match (checking, failed) {
        (true, _) => "Checking…",
        (false, true) => "Wrong password",
        (false, false) => "",
    };
    let edge = if failed {
        theme.text.0
    } else {
        theme.outline.0
    };
    let field = Rectangle::new()
        .width(320.0)
        .height(44.0)
        .radius(amane::Full)
        .fill(theme.surface.alpha(0.85))
        .border(2.0, edge)
        .padding(Padding {
            left: 18.0,
            right: 18.0,
            ..Default::default()
        })
        .align_child(Start, Center)
        .child(
            Row::new(children![
                ui::icon(glyph::LOCK, 16.0, theme.muted.0),
                TextInput::new(PASSWORD)
                    .placeholder("Password")
                    .password()
                    .focused()
                    .size(15.0)
                    .width(250.0)
                    .color(theme.text.0)
                    .on_submit(|password| {
                        if !password.is_empty() {
                            Lock::unlock(&password);
                            TextInput::set_text(PASSWORD, "");
                        }
                    }),
            ])
            .gap(12.0)
            .align(Center),
        );
    let content = Column::new(children![
        Text::new(clock.format("%H:%M"))
            .size(96.0)
            .weight(Weight::Bold)
            .color(Color::WHITE),
        Text::new(clock.format("%A, %-d %B"))
            .size(20.0)
            .color(Color::WHITE),
        ui::space(1.0, 40.0),
        Text::new(&System::read().user)
            .size(18.0)
            .color(Color::WHITE),
        field,
        ui::space(320.0, 20.0)
            .align_child(Center, Center)
            .child(Text::new(status).size(14.0).color(Color::WHITE)),
    ])
    .gap(12.0)
    .align(Center);
    let shade = ui::fill_parent()
        .fill(theme.surface.alpha(0.45))
        .align_child(Center, Center)
        .child(content);
    let back = ui::fill_parent().fill(theme.surface.0);
    // The compositor makes it as big as the monitor, whatever this says.
    LayerWindow::new()
        .width(1.0)
        .height(1.0)
        .child(match &config().wallpaper {
            // Blurred once, small, instead of on every frame.
            Some(path) => back.child(
                ui::fill_parent()
                    .fill(Image::cover(path).thumbnail(192, 108).blurred(3))
                    .child(shade),
            ),
            None => back.child(shade),
        })
}
