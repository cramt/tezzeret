//! The control center: tabs down the side, like Noctalia's.

use amane::{
    Audio, Bluetooth, Brightness, Center, Color, Column, Cpu, Full, Image, Media, Memory, Network,
    Notifications, Rectangle, Row, ScrollArea, Service, Start, Text, Weight, Widget, children,
};
use jiff::{ToSpan, civil::Date};

use crate::{
    audio::Level,
    config::{config, theme},
    popups,
    state::{Clock, DoNotDisturb, Panel, Panels, Tab},
    system::System,
    ui::{self, Children, glyph},
};

pub const SIZE: (f32, f32) = (590.0, 480.0);
const INNER: f32 = 496.0;
/// What's left under the heading.
const TALL: f32 = SIZE.1 - 28.0 - 46.0;

const TABS: [(Tab, char, &str); 7] = [
    (Tab::Home, glyph::HOME, "Home"),
    (Tab::Audio, glyph::VOLUME, "Audio"),
    (Tab::System, glyph::GAUGE, "System"),
    (Tab::Network, glyph::WIFI, "Network"),
    (Tab::Bluetooth, glyph::BLUETOOTH, "Bluetooth"),
    (Tab::Calendar, glyph::CALENDAR, "Calendar"),
    (Tab::Notifications, glyph::BELL, "Notifications"),
];

pub fn view(tab: Tab, month: i32) -> impl Widget {
    let side = TABS.iter().map(|(to, symbol, name)| {
        Box::new(ui::icon_button(name, *symbol, *to == tab, |_| {
            Panels::go_to(*to)
        })) as Box<dyn Widget>
    });
    let side = ui::card(48.0, SIZE.1 - 28.0)
        .padding(8.0)
        .child(Column::new(side.collect()).gap(6.0));

    let name = TABS
        .iter()
        .find(|(t, ..)| *t == tab)
        .map_or("", |(.., name)| name);
    let head = Row::new(children![
        ui::space(INNER - 80.0, 32.0)
            .align_child(Start, Center)
            .child(ui::title(name)),
        ui::icon_button("control-power", glyph::POWER, false, |_| Panels::toggle(
            Panel::Session,
            None
        )),
        ui::icon_button("control-close", glyph::CLOSE, false, |_| Panels::close()),
    ])
    .gap(8.0);
    let content = match tab {
        Tab::Home => home(),
        Tab::Audio => audio(),
        Tab::System => system(),
        Tab::Network => network(),
        Tab::Bluetooth => bluetooth(),
        Tab::Calendar => calendar(month),
        Tab::Notifications => notifications(),
    };
    ui::fill_parent().padding(14.0).child(
        Row::new(children![
            side,
            Column::new(children![head, Column::new(content).gap(12.0)]).gap(14.0)
        ])
        .gap(14.0),
    )
}

fn home() -> Children {
    let theme = theme();
    let clock = Clock::read();
    let system = System::read();
    let who = ui::card(INNER, 84.0)
        .padding(10.0)
        .align_child(Start, Center)
        .child(
            Column::new(children![
                ui::title(&system.user),
                ui::small(format!("{}@{}", system.user, system.host)),
                ui::small(format!("Up {}", system.uptime())),
            ])
            .gap(4.0),
        );
    let time = ui::card(300.0, 80.0).align_child(Center, Center).child(
        Row::new(children![
            Text::new(clock.format("%H:%M"))
                .size(30.0)
                .weight(Weight::Bold)
                .color(theme.accent.0),
            Column::new(children![
                ui::text(clock.format("%A")),
                ui::small(clock.format("%-d %B %Y"))
            ])
            .gap(2.0),
        ])
        .gap(16.0)
        .align(Center),
    );

    let (wifi, wired) = {
        let network = Network::read();
        (
            network.wifi_enabled(),
            matches!(network.link(), amane::Link::Wired),
        )
    };
    let bluetooth = Bluetooth::read().powered();
    let dnd = DoNotDisturb::read().0;
    let mic_off = Level::Microphone.muted();
    let toggle = |name: &'static str, symbol: char, on: bool, click: fn(bool)| {
        let color = if on { theme.on_accent.0 } else { theme.text.0 };
        let label = Column::new(children![
            ui::icon(symbol, 20.0, color),
            ui::small(name).color(color)
        ]);
        ui::button(name, 86.0, 80.0, on, move |_| click(on))
            .border(1.0, theme.outline.alpha(0.6))
            .child(label.gap(10.0).align(Center))
    };
    let network = if wired && !wifi {
        glyph::ETHERNET
    } else if wifi {
        glyph::WIFI
    } else {
        glyph::WIFI_OFF
    };
    let toggles = Column::new(children![
        Row::new(children![
            toggle("Wi-Fi", network, wifi, |on| Network::set_wifi(!on)),
            toggle(
                "Bluetooth",
                if bluetooth {
                    glyph::BLUETOOTH
                } else {
                    glyph::BLUETOOTH_OFF
                },
                bluetooth,
                |on| {
                    Bluetooth::set_powered(!on);
                }
            ),
        ])
        .gap(12.0),
        Row::new(children![
            toggle(
                "Quiet",
                if dnd { glyph::BELL_OFF } else { glyph::BELL },
                dnd,
                |_| DoNotDisturb::toggle()
            ),
            toggle(
                "Mic off",
                if mic_off { glyph::MIC_OFF } else { glyph::MIC },
                mic_off,
                |_| {
                    Audio::toggle_microphone_mute();
                }
            ),
        ])
        .gap(12.0),
    ])
    .gap(12.0);

    let mut all = children![
        who,
        Row::new(children![
            Column::new(children![playing(), time]).gap(12.0),
            toggles
        ])
        .gap(12.0),
        level(Level::Volume),
    ];
    if Brightness::read().present() {
        all.push(Box::new(level(Level::Brightness)));
    }
    all
}

fn playing() -> Rectangle {
    let theme = theme();
    let media = Media::read();
    let card = ui::card(300.0, 80.0)
        .padding(10.0)
        .align_child(Start, Center);
    let Some(player) = media.active() else {
        return card.child(
            Row::new(children![
                ui::space(56.0, 56.0)
                    .align_child(Center, Center)
                    .child(ui::icon(glyph::MUSIC, 28.0, theme.muted.0)),
                ui::text("Nothing playing"),
            ])
            .gap(12.0)
            .align(Center),
        );
    };
    let art = player.art_url().strip_prefix("file://").unwrap_or_default();
    let cover = ui::space(56.0, 56.0)
        .radius(6.0)
        .align_child(Center, Center);
    let cover = if !art.is_empty() && Image::loaded(art) {
        cover.fill(Image::cover(art).thumbnail(112, 112))
    } else {
        cover
            .fill(theme.surface.0)
            .child(ui::icon(glyph::MUSIC, 24.0, theme.muted.0))
    };
    let control = |id: &str, symbol: char, click: fn()| {
        ui::button(id, 24.0, 22.0, false, move |_| click()).child(ui::icon(
            symbol,
            14.0,
            theme.text.0,
        ))
    };
    let toggle = if player.playing() {
        glyph::PAUSE
    } else {
        glyph::PLAY
    };
    card.child(
        Row::new(children![
            cover,
            Column::new(children![
                ui::text(player.title()).elide(),
                ui::small(player.artist()).elide(),
                Row::new(children![
                    control("media-previous", glyph::PREVIOUS, Media::previous),
                    control("media-toggle", toggle, Media::play_pause),
                    control("media-next", glyph::NEXT, Media::next),
                ])
                .gap(4.0),
            ])
            .gap(1.0)
            .width(210.0),
        ])
        .gap(12.0)
        .align(Center),
    )
}

fn level(level: Level) -> Rectangle {
    let percent = match level {
        Level::Volume => Audio::read().volume(),
        Level::Microphone => Audio::read().microphone_volume(),
        Level::Brightness => Brightness::read().percent(),
    };
    ui::card(INNER, 56.0)
        .padding(10.0)
        .align_child(Center, Center)
        .child(
            Row::new(children![
                ui::icon_button(
                    &format!("mute-{level:?}"),
                    level.glyph(),
                    level.muted(),
                    move |_| level.toggle_mute()
                ),
                ui::slider(370.0, percent, move |to| level.set(to)),
                ui::space(40.0, 18.0)
                    .align_child(amane::End, Center)
                    .child(ui::text(format!("{percent}%"))),
            ])
            .gap(12.0)
            .align(Center),
        )
}

fn audio() -> Children {
    children![
        ui::small("Output"),
        level(Level::Volume),
        ui::small("Microphone"),
        level(Level::Microphone)
    ]
}

fn system() -> Children {
    let cpu = Cpu::read().percent();
    let memory = Memory::read();
    let system = System::read();
    let gib = |kib: u64| kib as f64 / f64::from(1 << 20);
    let gauge = |name: &str, percent: u8, detail: String| {
        ui::card(INNER, 72.0).align_child(Start, Center).child(
            Column::new(children![
                Row::new(children![
                    ui::space(300.0, 18.0).child(ui::text(name)),
                    ui::space(166.0, 18.0)
                        .align_child(amane::End, Start)
                        .child(ui::small(detail)),
                ]),
                ui::bar(466.0, 8.0, f32::from(percent) / 100.0, theme().accent.0),
            ])
            .gap(10.0),
        )
    };
    let mut all = children![
        gauge("Processor", cpu, format!("{cpu}%")),
        gauge(
            "Memory",
            memory.percent(),
            format!(
                "{:.1} of {:.0} GB",
                gib(memory.used_kib()),
                gib(memory.total_kib())
            ),
        ),
    ];
    if let Some((used, total)) = system.disk {
        let percent = (used * 100).checked_div(total).unwrap_or(0) as u8;
        let detail = format!("{:.0} of {:.0} GB", gib(used), gib(total));
        all.push(Box::new(gauge("Disk", percent, detail)));
    }
    if let Some(celsius) = system.celsius {
        all.push(Box::new(gauge(
            "Temperature",
            celsius.min(100),
            format!("{celsius} °C"),
        )));
    }
    all
}

/// A scrolling list of rows.
fn rows(id: &'static str, above: f32, rows: Children, empty: &str) -> Box<dyn Widget> {
    if rows.is_empty() {
        return Box::new(ui::small(empty));
    }
    Box::new(
        ScrollArea::new(id, Column::new(rows).gap(4.0))
            .width(INNER)
            .height(TALL - above),
    )
}

fn network() -> Children {
    let network = Network::read();
    let status = match network.link() {
        amane::Link::Wired => "Connected by cable".to_owned(),
        amane::Link::Wifi => format!("Connected to {}", network.ssid()),
        _ => "Not connected".to_owned(),
    };
    let on = network.wifi_enabled();
    let points = network.access_points().iter().map(|point| {
        let ssid = point.ssid().to_owned();
        let connected = network.ssid() == ssid;
        // Known and open networks connect straight away; the rest need a
        // password, which nmtui asks for.
        let direct = point.saved() || !point.secured();
        let detail = match (connected, direct) {
            (true, _) => "Connected",
            (false, true) => "",
            (false, false) => "Needs a password, opens nmtui",
        };
        let lead = ui::icon(glyph::WIFI, 18.0, theme().text.0);
        let detail = format!("{}% {detail}", point.strength());
        let id = format!("wifi-{ssid}");
        let name = ssid.clone();
        Box::new(ui::row(
            &id,
            INNER - 8.0,
            connected,
            lead,
            (&name, Some(detail.trim())),
            move |_| {
                if connected {
                    Network::disconnect();
                } else if direct {
                    Network::connect(&ssid, None);
                } else {
                    amane::spawn(&format!("{} nmtui", config().commands.terminal));
                    Panels::close();
                }
            },
        )) as Box<dyn Widget>
    });
    let mut all = children![head(&status, "network-toggle", on, |on| Network::set_wifi(
        !on
    ))];
    all.push(rows(
        "networks",
        38.0,
        points.collect(),
        if on {
            "No networks found"
        } else {
            "Wi-Fi is off"
        },
    ));
    all
}

fn head(status: &str, id: &str, on: bool, click: fn(bool)) -> Row {
    Row::new(children![
        ui::space(INNER - 60.0, 26.0)
            .align_child(Start, Center)
            .child(ui::text(status)),
        switch(id, on, click),
    ])
}

fn switch(id: &str, on: bool, click: fn(bool)) -> Rectangle {
    let theme = theme();
    let fill = if on { theme.accent.0 } else { theme.raised.0 };
    let knob = Rectangle::new()
        .width(18.0)
        .height(18.0)
        .radius(Full)
        .fill(theme.surface.0);
    ui::button(id, 44.0, 24.0, false, move |_| click(on))
        .radius(Full)
        .fill(fill)
        .padding(3.0)
        .align_child(
            if on {
                amane::Align::End
            } else {
                amane::Align::Start
            },
            Center,
        )
        .child(knob)
}

fn bluetooth() -> Children {
    let bluetooth = Bluetooth::read();
    if !bluetooth.available() {
        return children![ui::small("No Bluetooth adapter")];
    }
    let on = bluetooth.powered();
    let mut devices: Vec<_> = bluetooth.devices().iter().collect();
    devices.sort_by_key(|d| (!d.connected(), !d.paired(), d.name().to_lowercase()));
    let devices = devices.into_iter().map(|device| {
        let (path, connected, paired) = (
            device.path().to_owned(),
            device.connected(),
            device.paired(),
        );
        let state = match (connected, paired) {
            (true, _) => "Connected",
            (false, true) => "Paired",
            (false, false) => "New, click to pair",
        };
        let detail = device
            .battery()
            .map_or(state.to_owned(), |b| format!("{state}, battery {b}%"));
        let lead = ui::icon(glyph::BLUETOOTH, 18.0, theme().text.0);
        let id = format!("bluetooth-{path}");
        Box::new(ui::row(
            &id,
            INNER - 8.0,
            connected,
            lead,
            (device.name(), Some(&detail)),
            move |_| match (connected, paired) {
                (true, _) => Bluetooth::disconnect(&path),
                (false, true) => Bluetooth::connect(&path),
                (false, false) => Bluetooth::pair(&path),
            },
        )) as Box<dyn Widget>
    });
    let scanning = bluetooth.scanning();
    let status = match (on, scanning) {
        (false, _) => "Off",
        (true, true) => "Looking for devices…",
        (true, false) => "On",
    };
    let list = rows("bluetooth", 78.0, devices.collect(), "No devices");
    let mut all = children![head(status, "bluetooth-toggle", on, |on| {
        Bluetooth::set_powered(!on)
    })];
    if on {
        let (label, click): (_, fn()) = if scanning {
            ("Stop looking", Bluetooth::stop_scan)
        } else {
            ("Look for devices", Bluetooth::start_scan)
        };
        all.push(Box::new(
            ui::button("bluetooth-scan", 140.0, 28.0, false, move |_| click())
                .border(1.0, theme().outline.0)
                .child(ui::small(label)),
        ));
    }
    all.push(list);
    all
}

fn calendar(month: i32) -> Children {
    const CELL: f32 = 66.0;
    let theme = theme();
    let today = Clock::read().today();
    let first = month_start(today, month);
    let arrow = |id: &str, symbol: char, by: i32| {
        ui::icon_button(id, symbol, false, move |_| Panels::write().month += by)
    };
    let name = first.strftime("%B %Y").to_string();
    let head = Row::new(children![
        arrow("month-back", glyph::LEFT, -1),
        ui::button("month-now", INNER - 104.0, 32.0, false, |_| {
            Panels::write().month = 0
        })
        .child(ui::text(name)),
        arrow("month-next", glyph::RIGHT, 1),
    ])
    .gap(8.0);
    let mut grid: Children = Vec::new();
    let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].map(|day| {
        Box::new(
            ui::space(CELL, 24.0)
                .align_child(Center, Center)
                .child(ui::small(day)),
        ) as Box<dyn Widget>
    });
    grid.push(Box::new(Row::new(names.into())));
    for week in weeks(first) {
        let days = week.map(|day| {
            let color = match (day == today, day.month() == first.month()) {
                (true, _) => theme.on_accent.0,
                (false, true) => theme.text.0,
                (false, false) => theme.outline.0,
            };
            let circle = Rectangle::new()
                .width(36.0)
                .height(36.0)
                .radius(Full)
                .align_child(Center, Center);
            let circle = circle.fill(if day == today {
                theme.accent.0
            } else {
                Color::TRANSPARENT
            });
            let number = ui::text(day.day().to_string()).color(color);
            Box::new(
                ui::space(CELL, 50.0)
                    .align_child(Center, Center)
                    .child(circle.child(number)),
            ) as Box<dyn Widget>
        });
        grid.push(Box::new(Row::new(days.into())));
    }
    children![head, Column::new(grid)]
}

fn month_start(today: Date, away: i32) -> Date {
    today.first_of_month().saturating_add(away.months())
}

/// The six weeks from Monday that hold the month starting on `first`.
fn weeks(first: Date) -> [[Date; 7]; 6] {
    let monday = first.saturating_sub(i64::from(first.weekday().to_monday_zero_offset()).days());
    std::array::from_fn(|week| {
        std::array::from_fn(|day| monday.saturating_add(((week * 7 + day) as i64).days()))
    })
}

fn notifications() -> Children {
    if !config().notifications.enable {
        return children![ui::small("Something else shows notifications")];
    }
    let notifications = Notifications::read();
    if !notifications.running() {
        return children![ui::small("Another program has notifications")];
    }
    let cards = notifications.list().iter().rev();
    let cards = cards.map(|n| Box::new(popups::card(n, INNER - 8.0)) as Box<dyn Widget>);
    let quiet = DoNotDisturb::read().0;
    let mut all = children![Row::new(children![
        ui::button("clear-all", 90.0, 26.0, false, |_| Notifications::clear())
            .border(1.0, theme().outline.0)
            .child(ui::small("Clear all")),
        ui::space(INNER - 270.0, 26.0),
        ui::space(126.0, 26.0)
            .align_child(amane::End, Center)
            .child(ui::small("Do not disturb")),
        ui::space(10.0, 1.0),
        switch("dnd", quiet, |_| DoNotDisturb::toggle()),
    ])];
    all.push(rows("notifications", 38.0, cards.collect(), "Nothing new"));
    all
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn months_and_weeks() {
        assert_eq!(month_start(date(2026, 12, 24), 1), date(2027, 1, 1));
        assert_eq!(month_start(date(2026, 1, 31), -1), date(2025, 12, 1));
        // December 2026 starts on a Tuesday.
        let grid = weeks(date(2026, 12, 1));
        assert_eq!(grid[0][0], date(2026, 11, 30));
        assert_eq!(grid[5][6], date(2027, 1, 10));
    }
}
