//! tezzeret's shell: bar, launcher, clipboard, control center, notifications,
//! volume pop-ups and lock screen, drawn on the GPU by Amane.

mod apps;
mod audio;
mod bar;
mod clipboard;
mod config;
mod control;
mod desktop;
mod emoji;
mod files;
mod list;
mod lock;
mod panels;
mod popups;
mod state;
mod system;
mod tray;
mod ui;

use std::{env, io::Read, net::Shutdown, os::unix::net::UnixStream, process::ExitCode};

use amane::{App, IpcCall, Media, ipc_socket};
use anyhow::{Context, bail};

use crate::{
    audio::Level,
    config::{Config, config},
    state::{Bar, BarMode, Panel, Panels, Tab},
};

const USAGE: &str = "\
tezzeret-shell [--config FILE]           run the shell
tezzeret-shell [--config FILE] --check   only check the config
tezzeret-shell msg COMMAND [ARGUMENT]    tell the running shell to

  toggle launcher|emoji|clipboard|control|session
  bar toggle|auto-hide
  volume|microphone|brightness up|down|mute
  media toggle|next|previous
  screenshot
  lock";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("tezzeret-shell: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> anyhow::Result<()> {
    let mut args = env::args().skip(1);
    let mut path = None;
    let mut check = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => path = Some(args.next().context("--config needs a file")?.into()),
            "--check" => check = true,
            "msg" => return tell(&args.collect::<Vec<_>>()),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => bail!("don't know {other:?}\n{USAGE}"),
        }
    }
    let config = Config::read(path)?;
    if check {
        return Ok(());
    }
    config.install();

    let mut app = App::new()
        .font(&config::theme().font)
        .window_per_monitor(bar::view)
        .window_per_monitor(panels::view)
        .window_per_monitor(audio::osd)
        .lock(lock::view);
    // Reading notifications is what claims them.
    if config::config().notifications.enable {
        app = app.window_per_monitor(popups::view);
    }
    for (name, handler) in COMMANDS {
        app = app.ipc(name, *handler);
    }
    lock::resume();
    app.run();
    Ok(())
}

type Handler = fn(&[String]) -> String;

const COMMANDS: &[(&str, Handler)] = &[
    ("toggle", |args| {
        let panel = match word(args) {
            "launcher" => Panel::Launcher,
            "emoji" => Panel::Emoji,
            "clipboard" => Panel::Clipboard,
            "control" => Panel::Control(Tab::Home),
            "session" => Panel::Session,
            other => return unknown(other),
        };
        Panels::toggle(panel, None);
        OK.into()
    }),
    ("bar", |args| {
        match word(args) {
            "toggle" => Bar::toggle(BarMode::Hidden),
            "auto-hide" => Bar::toggle(BarMode::AutoHide),
            other => return unknown(other),
        }
        OK.into()
    }),
    ("volume", |args| level(Level::Volume, args)),
    ("microphone", |args| level(Level::Microphone, args)),
    ("brightness", |args| level(Level::Brightness, args)),
    ("media", |args| {
        match word(args) {
            "toggle" => Media::play_pause(),
            "next" => Media::next(),
            "previous" => Media::previous(),
            other => return unknown(other),
        }
        OK.into()
    }),
    ("screenshot", |_| {
        amane::spawn(&config().commands.screenshot);
        OK.into()
    }),
    ("lock", |_| {
        Panels::close();
        lock::start();
        OK.into()
    }),
];

const OK: &str = "ok";

fn word(args: &[String]) -> &str {
    args.first().map_or("", String::as_str)
}

fn unknown(what: &str) -> String {
    format!("don't know {what:?}")
}

fn level(level: Level, args: &[String]) -> String {
    match word(args) {
        "up" => level.nudge(1.0),
        "down" => level.nudge(-1.0),
        "mute" => level.toggle_mute(),
        other => return unknown(other),
    }
    OK.into()
}

fn tell(words: &[String]) -> anyhow::Result<()> {
    let [name, args @ ..] = words else {
        bail!("msg needs a command\n{USAGE}");
    };
    let mut socket = UnixStream::connect(ipc_socket()).context("the shell isn't running")?;
    IpcCall::new(name, args).write(&mut socket)?;
    socket.shutdown(Shutdown::Write)?;
    let mut answer = String::new();
    socket.read_to_string(&mut answer)?;
    match answer.trim() {
        OK => Ok(()),
        problem => bail!("{problem}"),
    }
}
