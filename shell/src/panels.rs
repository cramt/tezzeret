//! What opens over the windows: launcher, emoji, clipboard, session, tray menus
//! and the control center. One see-through window covers the monitor beside the
//! bar, so a click anywhere else closes what's open.

use amane::{
    Apps, Canvas, Center, Color, Column, DesktopApp, Full, Image, Key, Keyboard, Layer,
    LayerWindow, Monitor, Padding, Path, Rectangle, Row, Service, Shape, Start, TextInput, Widget,
    children, shapes,
};

use emojis::Emoji;

use crate::{
    apps,
    clipboard::{Clip, History, copy_text},
    config::{config, theme},
    control,
    emoji::Faces,
    files::Icons,
    list::List,
    lock,
    state::{Panel, Panels, SEARCH},
    tray::{Entry, Tray},
    ui::{self, Children, ROW, glyph},
};

pub fn view(monitor: &Monitor) -> LayerWindow {
    let panels = Panels::read();
    let shown = panels.on(monitor);
    let window = LayerWindow::new()
        .width(Full)
        .height(Full)
        .layer(Layer::Overlay)
        .namespace("tezzeret-panels")
        .visible(shown.is_some())
        .keyboard(if panels.is_open() {
            Keyboard::Exclusive
        } else {
            Keyboard::None
        });
    let Some((panel, fade)) = shown else {
        return window;
    };

    let backdrop = ui::fill_parent().on_click(|_| Panels::close());
    let content = match panel {
        Panel::Launcher => backdrop
            .align_child(Center, Center)
            .child(launcher(&panels, fade)),
        Panel::Emoji => backdrop
            .align_child(Center, Center)
            .child(emoji(&panels, fade)),
        Panel::Clipboard => backdrop
            .align_child(Center, Center)
            .child(clipboard(&panels, fade)),
        Panel::Session => backdrop
            .align_child(Center, Center)
            .child(session(&panels, fade)),
        Panel::TrayMenu => backdrop
            .align_child(Start, amane::End)
            .child(tray_menu(fade)),
        Panel::Control(tab) => backdrop
            .align_child(Start, Center)
            .child(docked(control::view(tab, panels.month), fade)),
    };
    window.on_key(move |key| pressed(panel, key)).child(content)
}

/// Out of the middle of the screen, a little smaller at first.
fn floating(panel: Rectangle, fade: f32) -> Rectangle {
    panel.opacity(fade).scale(0.96 + 0.04 * fade)
}

const CORNER: f32 = 12.0;

/// Grown out of the bar, with the corners where they meet rounded inwards.
fn docked(content: impl Widget + 'static, fade: f32) -> Rectangle {
    let (width, height) = control::SIZE;
    let color = theme().surface.0;
    let corner = |flip: bool| {
        let (near, far) = if flip { (CORNER, 0.0) } else { (0.0, CORNER) };
        Canvas::new().width(CORNER).height(CORNER).shapes(shapes![
            Path::new()
                .move_to(0.0, near)
                .line_to(0.0, far)
                .line_to(CORNER, far)
                .quad_to(0.0, far, 0.0, near)
                .close()
                .fill(color)
        ])
    };
    let body = Rectangle::new()
        .width(width)
        .height(height)
        .radius_top_right(CORNER)
        .radius_bottom_right(CORNER)
        .fill(color)
        .on_click(|_| {})
        .child(content);
    Rectangle::new()
        .width(width)
        .height(height + 2.0 * CORNER)
        .translate(-24.0 * (1.0 - fade), 0.0)
        .opacity(fade)
        .child(Column::new(children![corner(false), body, corner(true)]))
}

fn pressed(panel: Panel, key: Key) {
    if key == Key::Escape {
        return Panels::close();
    }
    // Let go of right here: moving the selection writes to the same service,
    // which waits for every reader.
    let query = Panels::read().query.clone();
    match panel {
        Panel::Launcher => {
            let len = found(Apps::read().list(), &query).len();
            walk(key, 1, len, ROWS);
        }
        Panel::Clipboard => walk(key, 1, clips(&query).len(), CLIPS),
        Panel::Emoji => {
            let len = pickable(&Faces::read(), &query).len();
            walk(key, COLUMNS as isize, len, COLUMNS * EMOJI_ROWS);
        }
        Panel::Session => {
            let by = match key {
                Key::Left => Some(-1),
                Key::Right => Some(1),
                Key::Enter => {
                    let picked = Panels::read().list.picked(SESSION.len());
                    return SESSION[picked].run();
                }
                key => List::step(key, 1),
            };
            if let Some(by) = by {
                Panels::write().list.go(by, SESSION.len(), SESSION.len());
            }
        }
        Panel::TrayMenu | Panel::Control(_) => {}
    }
}

fn walk(key: Key, columns: isize, len: usize, room: usize) {
    if let Some(by) = List::step(key, columns) {
        Panels::write().list.go(by, len, room);
    }
}

/// A box that has the keyboard and filters the list.
fn search(width: f32, hint: &str, submit: impl Fn(String) + 'static) -> Rectangle {
    let theme = theme();
    Rectangle::new()
        .width(width)
        .height(38.0)
        .radius(8.0)
        .fill(theme.surface.0)
        .border(2.0, theme.accent.0)
        .padding(Padding {
            left: 14.0,
            right: 14.0,
            ..Default::default()
        })
        .align_child(Start, Center)
        .child(
            TextInput::new(SEARCH)
                .placeholder(hint)
                .focused()
                .size(14.0)
                .color(theme.text.0)
                .on_change(|query| Panels::search(query.trim().to_lowercase()))
                .on_submit(submit),
        )
}

fn nothing(text: &str) -> Box<dyn Widget> {
    Box::new(ui::small(text))
}

fn scrolled(len: usize, room: usize) -> impl Fn(amane::Scroll) {
    move |by| {
        let by = if by.y > 0.0 { 1 } else { -1 };
        Panels::write().list.go(by, len, room);
    }
}

const ROWS: usize = 9;

fn launch_picked() {
    let (query, list) = {
        let panels = Panels::read();
        (panels.query.clone(), panels.list)
    };
    let picked = {
        let apps = Apps::read();
        let found = found(apps.list(), &query);
        match found.get(list.picked(found.len())) {
            Some(Found::App(app)) => Some(Found::App((*app).clone())),
            Some(Found::Session(action)) => Some(Found::Session(*action)),
            None => None,
        }
    };
    match picked {
        Some(Found::App(app)) => {
            apps::launch(app);
            Panels::close();
        }
        Some(Found::Session(action)) => action.run(),
        None => {}
    }
}

/// What the launcher lists.
enum Found<A> {
    App(A),
    Session(Session),
}

/// The apps, and above them the session's own actions once three letters of
/// one are typed: "log" for logging out, without reaching for the mouse.
fn found<'a>(apps: &'a [DesktopApp], query: &str) -> Vec<Found<&'a DesktopApp>> {
    let query = query.trim().to_lowercase();
    let actions = SESSION
        .into_iter()
        .filter(|action| query.len() >= 3 && action.words().iter().any(|w| w.starts_with(&query)))
        .map(Found::Session);
    actions
        .chain(apps::matching(apps, &query).into_iter().map(Found::App))
        .collect()
}

fn launcher(panels: &Panels, fade: f32) -> Rectangle {
    let icons = Icons::read();
    let apps = Apps::read();
    let found = found(apps.list(), &panels.query);
    let picked = panels.list.picked(found.len());
    let mut rows: Children = Vec::new();
    for at in panels.list.visible(found.len(), ROWS) {
        let app = match &found[at] {
            Found::App(app) => *app,
            Found::Session(action) => {
                let action = *action;
                let (symbol, name) = action.look();
                let color = if at == picked {
                    theme().on_accent.0
                } else {
                    theme().text.0
                };
                rows.push(Box::new(ui::row(
                    &format!("app-{at}"),
                    716.0,
                    at == picked,
                    ui::icon(symbol, 28.0, color),
                    (name, Some("Session")),
                    move |_| action.run(),
                )));
                continue;
            }
        };
        let lead = ui::picture(
            app.icon().and_then(|i| icons.find(i)).as_deref(),
            36.0,
            glyph::WINDOW,
        );
        let clicked = app.clone();
        let lines = (app.name(), app.description());
        rows.push(Box::new(ui::row(
            &format!("app-{at}"),
            716.0,
            at == picked,
            lead,
            lines,
            move |_| {
                apps::launch(clicked.clone());
                Panels::close();
            },
        )));
    }
    if rows.is_empty() {
        // The first look for icons takes a few seconds.
        rows.push(nothing(if apps.list().is_empty() {
            "Looking for apps…"
        } else {
            "No results found"
        }));
    }
    let list = Rectangle::new()
        .width(716.0)
        .height(ROWS as f32 * (ROW + 4.0))
        .on_scroll(scrolled(found.len(), ROWS))
        .child(Column::new(rows).gap(4.0));
    let foot = ui::card(716.0, 66.0).align_child(Center, Center).child(
        Row::new(children![
            search(630.0, "Search applications…", |_| launch_picked()),
            ui::icon_button("launcher-power", glyph::POWER, false, |_| Panels::toggle(
                Panel::Session,
                None
            )),
        ])
        .gap(12.0)
        .align(Center),
    );
    floating(ui::surface(760.0, 594.0), fade)
        .align_child(Center, Center)
        .child(Column::new(children![list, foot]).gap(12.0))
}

const COLUMNS: usize = 11;
const EMOJI_ROWS: usize = 7;
const CELL: f32 = 46.0;

/// Without the ones too new for the font.
fn pickable(faces: &Faces, query: &str) -> Vec<&'static Emoji> {
    let mut found = apps::emoji(query);
    found.retain(|emoji| !faces.is_missing(emoji));
    found
}

fn pick_emoji() {
    let (query, list) = {
        let panels = Panels::read();
        (panels.query.clone(), panels.list)
    };
    let found = pickable(&Faces::read(), &query);
    if let Some(emoji) = found.get(list.picked(found.len())) {
        copy_and_close(emoji.as_str());
    }
}

fn copy_and_close(text: &str) {
    let text = text.to_owned();
    std::thread::spawn(move || copy_text(&text));
    Panels::close();
}

fn emoji(panels: &Panels, fade: f32) -> Rectangle {
    let faces = Faces::read();
    let found = pickable(&faces, &panels.query);
    let picked = panels.list.picked(found.len());
    // Whole rows, so nothing shifts sideways while scrolling.
    let all_rows = found.len().div_ceil(COLUMNS);
    let mut by_row = List::default();
    by_row.go((picked / COLUMNS) as isize, all_rows, EMOJI_ROWS);
    let mut rows: Children = Vec::new();
    for row in by_row.visible(all_rows, EMOJI_ROWS) {
        let from = row * COLUMNS;
        let cells = found[from..found.len().min(from + COLUMNS)]
            .iter()
            .enumerate();
        let cells = cells.map(|(column, emoji)| {
            let at = from + column;
            let glyph = emoji.as_str();
            let cell = ui::button(&format!("emoji-{at}"), CELL, CELL, false, move |_| {
                copy_and_close(glyph)
            });
            let edge = if at == picked {
                theme().accent.0
            } else {
                Color::TRANSPARENT
            };
            let face = match faces.get(emoji) {
                Some(path) => ui::space(28.0, 28.0).fill(Image::contain(path)),
                None => ui::space(28.0, 28.0),
            };
            Box::new(cell.border(2.0, edge).child(face)) as Box<dyn Widget>
        });
        rows.push(Box::new(Row::new(cells.collect())));
    }
    let name = found.get(picked).map_or("No results found", |e| e.name());
    let width = COLUMNS as f32 * CELL;
    let len = found.len();
    let grid = Rectangle::new()
        .width(width)
        .height(EMOJI_ROWS as f32 * CELL)
        .on_scroll(move |by| {
            let by = if by.y > 0.0 {
                COLUMNS as isize
            } else {
                -(COLUMNS as isize)
            };
            Panels::write().list.go(by, len, COLUMNS * EMOJI_ROWS);
        })
        .child(Column::new(rows));
    floating(ui::surface(width + 40.0, 450.0), fade)
        .align_child(Center, Center)
        .child(
            Column::new(children![
                search(width, "Search emoji…", |_| pick_emoji()),
                grid,
                ui::space(width, 16.0).child(ui::small(name).elide()),
            ])
            .gap(12.0),
        )
}

const CLIPS: usize = 8;

fn clips(query: &str) -> Vec<Clip> {
    History::read()
        .clips()
        .iter()
        .filter(|c| c.matches(query))
        .cloned()
        .collect()
}

fn copy_picked() {
    let (query, list) = {
        let panels = Panels::read();
        (panels.query.clone(), panels.list)
    };
    let found = clips(&query);
    if let Some(clip) = found.get(list.picked(found.len())) {
        clip.clone().copy();
        Panels::close();
    }
}

fn clipboard(panels: &Panels, fade: f32) -> Rectangle {
    let found = clips(&panels.query);
    let picked = panels.list.picked(found.len());
    let mut rows: Children = Vec::new();
    for at in panels.list.visible(found.len(), CLIPS) {
        let clip = found[at].clone();
        let (lead, line) = match &clip {
            Clip::Text(text) => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                (ui::space(0.0, 24.0), line.chars().take(80).collect())
            }
            Clip::Image(path) => (
                ui::picture(Some(path), 36.0, glyph::IMAGE),
                "Image".to_owned(),
            ),
        };
        rows.push(Box::new(ui::row(
            &format!("clip-{at}"),
            280.0,
            at == picked,
            lead,
            (&line, None),
            move |_| {
                clip.clone().copy();
                Panels::close();
            },
        )));
    }
    if rows.is_empty() {
        rows.push(nothing("Clipboard history is empty"));
    }
    let list = Rectangle::new()
        .width(280.0)
        .height(CLIPS as f32 * (ROW + 4.0))
        .on_scroll(scrolled(found.len(), CLIPS))
        .child(Column::new(rows).gap(4.0));
    let preview = ui::card(420.0, CLIPS as f32 * (ROW + 4.0) + 10.0).clip();
    let preview = match found.get(picked) {
        Some(Clip::Text(text)) => {
            // More never fits, and laying out megabytes takes a while.
            let start: String = text.chars().take(2000).collect();
            preview.child(ui::text(start).wrap().max_lines(20))
        }
        Some(Clip::Image(path)) => {
            preview.child(ui::fill_parent().fill(Image::contain(path).thumbnail(800, 800)))
        }
        None => preview,
    };
    let head = Row::new(children![
        ui::space(290.0, 32.0)
            .align_child(Start, Center)
            .child(ui::title("Clipboard")),
        ui::space(326.0, 32.0)
            .align_child(Start, Center)
            .child(ui::title("Entry")),
        ui::icon_button("clip-clear", glyph::DELETE, false, |_| History::write()
            .clear()),
        ui::icon_button("clip-close", glyph::CLOSE, false, |_| Panels::close()),
    ])
    .gap(10.0);
    let left = Column::new(children![
        search(280.0, "Filter clipboard…", |_| copy_picked()),
        list
    ])
    .gap(10.0);
    floating(ui::surface(764.0, 510.0), fade)
        .align_child(Center, Center)
        .child(
            Column::new(children![
                head,
                Row::new(children![left, preview]).gap(20.0)
            ])
            .gap(10.0),
        )
}

#[derive(Clone, Copy)]
enum Session {
    Lock,
    Suspend,
    Logout,
    Reboot,
    Shutdown,
}

const SESSION: [Session; 5] = [
    Session::Lock,
    Session::Suspend,
    Session::Logout,
    Session::Reboot,
    Session::Shutdown,
];

impl Session {
    fn look(self) -> (char, &'static str) {
        match self {
            Self::Lock => (glyph::LOCK, "Lock"),
            Self::Suspend => (glyph::SLEEP, "Suspend"),
            Self::Logout => (glyph::LOGOUT, "Log out"),
            Self::Reboot => (glyph::RESTART, "Reboot"),
            Self::Shutdown => (glyph::POWER, "Shut down"),
        }
    }

    /// What finds it in the launcher.
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Lock => &["lock"],
            Self::Suspend => &["suspend", "sleep"],
            Self::Logout => &["log out", "logout", "sign out", "exit"],
            Self::Reboot => &["reboot", "restart"],
            Self::Shutdown => &["shut down", "shutdown", "power off", "poweroff"],
        }
    }

    fn run(self) {
        Panels::close();
        let commands = &config().commands;
        match self {
            Self::Lock => lock::start(),
            Self::Suspend => amane::spawn(&commands.suspend),
            Self::Logout => amane::spawn(&commands.logout),
            Self::Reboot => amane::spawn(&commands.reboot),
            Self::Shutdown => amane::spawn(&commands.shutdown),
        }
    }
}

fn session(panels: &Panels, fade: f32) -> Rectangle {
    let picked = panels.list.picked(SESSION.len());
    let buttons = SESSION.iter().enumerate().map(|(at, action)| {
        let (symbol, name) = action.look();
        let on = at == picked;
        let color = if on {
            theme().on_accent.0
        } else {
            theme().text.0
        };
        let button = ui::button(name, 100.0, 100.0, on, |_| action.run()).child(
            Column::new(children![
                ui::icon(symbol, 28.0, color),
                ui::small(name).color(color)
            ])
            .gap(12.0)
            .align(Center),
        );
        Box::new(button) as Box<dyn Widget>
    });
    floating(ui::surface(580.0, 140.0), fade)
        .align_child(Center, Center)
        .child(Row::new(buttons.collect()).gap(10.0))
}

fn tray_menu(fade: f32) -> Rectangle {
    const WIDTH: f32 = 260.0;
    const LINE: f32 = 30.0;
    let theme = theme();
    let tray = Tray::read();
    let Some(menu) = tray.menu() else {
        return ui::space(0.0, 0.0);
    };
    let (submenu, entries) = menu.shown();
    let mut lines: Children = Vec::new();
    let mut height = LINE;
    let heading = submenu.unwrap_or(&menu.title);
    if submenu.is_some() {
        lines.push(Box::new(
            ui::button("menu-back", WIDTH, LINE, false, |_| Tray::browse(None))
                .align_child(Start, Center)
                .child(
                    Row::new(children![
                        ui::icon(glyph::LEFT, 16.0, theme.muted.0),
                        ui::text(heading)
                    ])
                    .gap(8.0)
                    .align(Center),
                ),
        ));
    } else {
        lines.push(Box::new(
            ui::space(WIDTH, LINE)
                .padding(Padding {
                    left: 10.0,
                    ..Default::default()
                })
                .align_child(Start, Center)
                .child(ui::small(heading).elide()),
        ));
    }
    for entry in entries {
        match entry {
            Entry::Separator => {
                height += 9.0;
                lines.push(Box::new(
                    ui::space(WIDTH, 9.0)
                        .align_child(Center, Center)
                        .child(ui::space(WIDTH - 16.0, 1.0).fill(theme.outline.0)),
                ));
            }
            Entry::Action {
                id,
                label,
                enabled,
                checked,
                submenu,
            } => {
                height += LINE;
                let (id, enabled, deeper) = (*id, *enabled, !submenu.is_empty());
                let target = menu.clone();
                let color = if enabled {
                    theme.text.0
                } else {
                    theme.outline.0
                };
                let mark = match checked {
                    Some(true) => ui::space(16.0, 16.0).child(ui::icon(glyph::CHECK, 14.0, color)),
                    _ => ui::space(16.0, 16.0),
                };
                let mut parts = children![
                    mark,
                    ui::space(WIDTH - 70.0, LINE)
                        .align_child(Start, Center)
                        .child(ui::text(label).color(color).elide()),
                ];
                if deeper {
                    parts.push(Box::new(ui::icon(glyph::RIGHT, 16.0, color)));
                }
                let line = Row::new(parts).gap(6.0).align(Center);
                let line = if enabled {
                    ui::button(&format!("menu-{id}"), WIDTH, LINE, false, move |_| {
                        if deeper {
                            Tray::browse(Some(id));
                        } else {
                            target.click(id);
                            Panels::close();
                        }
                    })
                    .child(line)
                } else {
                    ui::space(WIDTH, LINE).child(line)
                };
                lines.push(Box::new(line.align_child(Start, Center).padding(Padding {
                    left: 6.0,
                    ..Default::default()
                })));
            }
        }
    }
    let menu = ui::surface(WIDTH + 12.0, height + 12.0)
        .padding(6.0)
        .opacity(fade)
        .child(Column::new(lines));
    // Next to the bar, off the bottom edge.
    ui::space(WIDTH + 20.0, height + 20.0).child(menu.translate(6.0, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actions(query: &str) -> Vec<&'static str> {
        found(&[], query)
            .into_iter()
            .filter_map(|f| match f {
                Found::Session(action) => Some(action.look().1),
                Found::App(_) => None,
            })
            .collect()
    }

    #[test]
    fn the_launcher_finds_logging_out() {
        assert_eq!(actions("log"), ["Log out"]);
        assert_eq!(actions("Logout"), ["Log out"]);
        assert_eq!(actions("shut"), ["Shut down"]);
        assert_eq!(actions("res"), ["Reboot"]);
        // Too short to mean it: "s" is for apps.
        assert!(actions("lo").is_empty());
        assert!(actions("").is_empty());
    }
}
