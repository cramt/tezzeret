//! A window manager for river that tiles like COSMIC does.

mod action;
mod anim;
mod config;
mod desk;
mod input;
mod paint;
mod river;
mod tap;
mod wm;
mod workspaces;

use std::path::PathBuf;

use anyhow::{Context, bail};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use tracing_subscriber::EnvFilter;
use wayland_client::Connection;

const USAGE: &str = "\
tezzeret: COSMIC-style tiling for river

usage: river -c tezzeret
       tezzeret [--config FILE] [--check]

  --config FILE  instead of ~/.config/tezzeret/config.toml
  --check        read the config, say what is wrong with it, and quit";

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let mut path = None;
    let mut only_check = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--config") => {
                path = Some(PathBuf::from(args.next().context("--config needs a file")?));
            }
            Some("--check") => only_check = true,
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => bail!("what is {}?\n\n{USAGE}", arg.display()),
        }
    }
    let config = config::Config::load(path)?;
    if only_check {
        return Ok(());
    }

    let connection = Connection::connect_to_env().context("is river running?")?;
    let mut queue = connection.new_event_queue();
    let _registry = connection.display().get_registry(&queue.handle(), ());
    let mut app = wm::App::new(config);
    queue.roundtrip(&mut app)?;
    app.check_globals()?;
    app.run_startup();

    while !app.done {
        queue.dispatch_pending(&mut app)?;
        app.tick();
        connection.flush()?;
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        let timeout = app
            .timeout()
            .map(Timespec::try_from)
            .transpose()
            .context("a timeout that makes no sense")?;
        let ready = {
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN)];
            match poll(&mut fds, timeout.as_ref()) {
                Ok(n) => n > 0,
                Err(Errno::INTR) => false,
                Err(e) => return Err(e.into()),
            }
        };
        if ready {
            guard.read()?;
        }
    }
    Ok(())
}
