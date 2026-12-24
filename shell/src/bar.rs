//! The bar on the left edge of every monitor.

use std::sync::atomic::{AtomicBool, Ordering};

use amane::{
    Animation, Apps, Audio, Battery, Bluetooth, Brightness, Button, Canvas, Center, Color, Column,
    Cpu, End, Full, Horizontal, Layer, LayerWindow, Margin, Media, Monitor, Path, Pointer,
    Rectangle, Service, Shape, Stack, Start, Widget, Zone, children, shapes,
};

use crate::{
    audio::Level,
    config::{config, theme},
    desktop::{Desktop, Workspace},
    files::Icons,
    state::{Bar, BarMode, Clock, Panel, Panels, Tab},
    tray::{Item, Tray},
    ui::{self, Children, glyph},
};

pub fn view(monitor: &Monitor) -> LayerWindow {
    let bar = Bar::read();
    let width = config().bar.width;
    let out = bar.slide.value();
    // A strip stays on screen for the pointer to find.
    let left = -((width - 2.0) * (1.0 - out)).round() as i32;

    let ends = |vertical: amane::Align, children: Children| {
        ui::fill_parent()
            .align_child(Center, vertical)
            .child(Column::new(children).gap(8.0).align(Center))
    };

    LayerWindow::new()
        .width(width)
        .height(Full)
        .anchor_horizontal(Horizontal::Left)
        .margin(Margin {
            left,
            ..Margin::default()
        })
        .layer(Layer::Top)
        .space(if bar.mode == BarMode::AutoHide {
            Zone::Ignore
        } else {
            Zone::Reserve
        })
        .namespace("tezzeret-bar")
        .visible(bar.mode != BarMode::Hidden)
        .child(
            ui::fill_parent()
                .fill(theme().surface.0)
                .padding(amane::Padding {
                    top: 10.0,
                    bottom: 10.0,
                    ..Default::default()
                })
                .on_hover(Bar::hover)
                .child(Stack::new(children![
                    warm_up(),
                    ends(Start.into(), top(monitor)),
                    ends(Center.into(), workspaces(monitor)),
                    ends(End.into(), bottom(monitor)),
                ])),
        )
}

/// Amane builds its vector shaders the first time a window has a curve in it.
/// That takes a moment, and is better spent at login than when the first panel
/// opens, so the first bar draws one nobody can see.
fn warm_up() -> Rectangle {
    static DONE: AtomicBool = AtomicBool::new(false);
    let speck = ui::space(2.0, 2.0);
    // The first call is only to size the window, and draws nothing.
    if amane::window_size().0 == 0.0 || DONE.swap(true, Ordering::Relaxed) {
        return speck;
    }
    let curve = Path::new()
        .move_to(0.0, 0.0)
        .quad_to(2.0, 0.0, 2.0, 2.0)
        .close();
    let color = theme().surface.0;
    speck.child(
        Canvas::new()
            .width(2.0)
            .height(2.0)
            .shapes(shapes![curve.fill(color)]),
    )
}

/// A thing on the bar: clicks open its panel next to it.
fn item(id: &str, height: f32, monitor: &Monitor, panel: Panel) -> Rectangle {
    let id = format!("bar-{id}-{}", monitor.name);
    let name = monitor.name.clone();
    ui::button(&id, 28.0, height, false, move |_| {
        Panels::toggle(panel, Some(name.clone()))
    })
}

fn glyph(glyph: char) -> impl Widget {
    ui::icon(glyph, 16.0, theme().text.0)
}

fn top(monitor: &Monitor) -> Children {
    let clock = Clock::read();
    let cpu = Cpu::read().percent();
    let mut all = children![
        item("launcher", 28.0, monitor, Panel::Launcher).child(glyph(glyph::SEARCH)),
        item("clock", 40.0, monitor, Panel::Control(Tab::Calendar)).child(
            Column::new(children![
                ui::text(clock.format("%H")),
                ui::text(clock.format("%M"))
            ])
            .align(Center),
        ),
        item("system", 48.0, monitor, Panel::Control(Tab::System)).child(
            Column::new(children![
                glyph(glyph::GAUGE),
                ui::bar(18.0, 4.0, f32::from(cpu) / 100.0, theme().accent.0),
                ui::small(format!("{cpu}%")).size(11.0),
            ])
            .gap(4.0)
            .align(Center),
        ),
    ];
    if let Some(window) = Desktop::read().focused() {
        // Its id is usually its icon's name too, or else its app's.
        let icons = Icons::read();
        let path = icons.find(&window.app_id).or_else(|| {
            let apps = Apps::read();
            let mut apps = apps.list().iter();
            let app = apps.find(|app| app.name().eq_ignore_ascii_case(&window.app_id))?;
            icons.find(app.icon()?)
        });
        all.push(Box::new(ui::picture(path.as_deref(), 18.0, glyph::WINDOW)));
    }
    all.push(Box::new(media(monitor)));
    all
}

fn media(monitor: &Monitor) -> Rectangle {
    let media = Media::read();
    let symbol = match media.active() {
        None => glyph::MUSIC_OFF,
        Some(_) if media.playing() => glyph::PAUSE,
        Some(_) => glyph::PLAY,
    };
    let there = media.active().is_some();
    let name = monitor.name.clone();
    // Left plays and pauses, the wheel button skips, right shows what it is.
    ui::button(
        &format!("bar-media-{name}"),
        28.0,
        28.0,
        false,
        move |button| match button {
            Button::Left if there => Media::play_pause(),
            Button::Middle => Media::next(),
            _ => Panels::toggle(Panel::Control(Tab::Home), Some(name.clone())),
        },
    )
    .child(glyph(symbol))
}

/// How big each workspace's pill is, so it can grow and shrink.
#[derive(Default)]
struct Pills(std::collections::HashMap<(String, String), Animation>);

impl Service for Pills {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {}
}

const SMALL: f32 = 16.0;
const LONG: f32 = 34.0;

/// Called when workspaces change, as views can't.
pub fn animate_pills(monitor: &str, workspaces: &[Workspace]) {
    let mut pills = Pills::write();
    for workspace in workspaces {
        let to = if workspace.active { LONG } else { SMALL };
        let key = (monitor.to_owned(), workspace.name.clone());
        pills
            .0
            .entry(key)
            .or_insert_with(|| Animation::new(to))
            .to(to);
    }
}

fn workspaces(monitor: &Monitor) -> Children {
    let theme = theme();
    let desktop = Desktop::read();
    let pills = Pills::read();
    let pill = |workspace: &Workspace| {
        let key = (monitor.name.clone(), workspace.name.clone());
        let still = if workspace.active { LONG } else { SMALL };
        let height = pills.0.get(&key).map_or(still, Animation::value);
        let (fill, text) = match (workspace.active, workspace.urgent) {
            (true, _) => (theme.accent.0, theme.on_accent.0),
            (false, true) => (theme.text.0, theme.on_accent.0),
            (false, false) => (theme.outline.0, theme.surface.0),
        };
        let target = workspace.clone();
        Rectangle::new()
            .width(SMALL)
            .height(height)
            .radius(Full)
            .fill(fill)
            .cursor(Pointer)
            .on_click(move |_| target.activate())
            .align_child(Center, Center)
            .child(ui::small(&workspace.name).size(11.0).color(text))
    };
    let all = desktop.workspaces(&monitor.name).iter();
    vec![Box::new(
        Column::new(all.map(|w| Box::new(pill(w)) as Box<dyn Widget>).collect())
            .gap(5.0)
            .align(Center),
    )]
}

fn bottom(monitor: &Monitor) -> Children {
    let mut all: Children = Vec::new();
    for tray_item in Tray::read().items() {
        all.push(Box::new(tray(tray_item, monitor)));
    }
    {
        let battery = Battery::read();
        if battery.present() {
            let symbol = if battery.charging() {
                glyph::CHARGING
            } else {
                glyph::BATTERY
            };
            let percent = battery.percent();
            all.push(Box::new(labelled(
                "battery",
                symbol,
                percent,
                monitor,
                Panel::Control(Tab::System),
            )));
        }
    }
    let volume = Audio::read().volume();
    all.push(Box::new(
        labelled(
            "volume",
            Level::Volume.glyph(),
            volume,
            monitor,
            Panel::Control(Tab::Audio),
        )
        .on_scroll(|by| Level::Volume.nudge(-by.y)),
    ));
    let (present, percent) = {
        let brightness = Brightness::read();
        (brightness.present(), brightness.percent())
    };
    if present {
        all.push(Box::new(
            labelled(
                "brightness",
                glyph::BRIGHTNESS,
                percent,
                monitor,
                Panel::Control(Tab::Home),
            )
            .on_scroll(|by| Level::Brightness.nudge(-by.y)),
        ));
    }
    let (available, powered) = {
        let bluetooth = Bluetooth::read();
        (bluetooth.available(), bluetooth.powered())
    };
    if available {
        let symbol = if powered {
            glyph::BLUETOOTH
        } else {
            glyph::BLUETOOTH_OFF
        };
        all.push(Box::new(
            item("bluetooth", 28.0, monitor, Panel::Control(Tab::Bluetooth)).child(glyph(symbol)),
        ));
    }
    all.push(Box::new(
        item("control", 28.0, monitor, Panel::Control(Tab::Home)).child(glyph(glyph::TUNE)),
    ));
    all
}

fn labelled(id: &str, symbol: char, value: u8, monitor: &Monitor, panel: Panel) -> Rectangle {
    item(id, 38.0, monitor, panel).child(
        Column::new(children![
            glyph(symbol),
            ui::small(value.to_string()).size(11.0)
        ])
        .gap(4.0)
        .align(Center),
    )
}

fn tray(item: &Item, monitor: &Monitor) -> Rectangle {
    let icon = item
        .icon
        .clone()
        .or_else(|| Icons::read().find(&item.icon_name));
    let target = item.clone();
    let name = monitor.name.clone();
    let id = format!("tray-{:?}-{name}", item.address);
    let edge = if item.urgent {
        theme().accent.0
    } else {
        Color::TRANSPARENT
    };
    ui::button(&id, 28.0, 26.0, false, move |button| {
        let menu = button == Button::Right || (button == Button::Left && target.only_menu);
        if menu {
            Panels::toggle(Panel::TrayMenu, Some(name.clone()));
            target.open_menu();
        } else if button == Button::Left {
            target.activate();
        } else {
            target.activate_secondary();
        }
    })
    .border(1.0, edge)
    .child(ui::picture(icon.as_deref(), 18.0, glyph::WINDOW))
}
