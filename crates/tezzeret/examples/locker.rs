//! Locks the screen until its standard input closes, for testing. No password,
//! and so no PAM, which the Nix sandbox doesn't have.

use std::io::Read;

use anyhow::Context;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, protocol::wl_registry};
use wayland_protocols::ext::session_lock::v1::client::{
    ext_session_lock_manager_v1::ExtSessionLockManagerV1,
    ext_session_lock_v1::{self, ExtSessionLockV1},
};

#[derive(Default)]
struct Locker {
    manager: Option<ExtSessionLockManagerV1>,
    locked: bool,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Locker {
    fn event(
        locker: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
            && interface == "ext_session_lock_manager_v1"
        {
            locker.manager = Some(registry.bind(name, 1, qh, ()));
        }
    }
}

impl Dispatch<ExtSessionLockV1, ()> for Locker {
    fn event(
        locker: &mut Self,
        _: &ExtSessionLockV1,
        event: ext_session_lock_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            ext_session_lock_v1::Event::Locked => locker.locked = true,
            other => panic!("not locked: {other:?}"),
        }
    }
}
delegate_noop!(Locker: ExtSessionLockManagerV1);

fn main() -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    let _registry = connection.display().get_registry(&qh, ());
    let mut locker = Locker::default();
    queue.roundtrip(&mut locker)?;
    let manager = locker.manager.clone().context("can't lock here")?;
    // Without anything to show, river blanks the screen after a moment.
    let lock = manager.lock(&qh, ());
    while !locker.locked {
        queue.blocking_dispatch(&mut locker)?;
    }
    println!("locked");
    std::io::stdin().read_to_end(&mut Vec::new())?;
    lock.unlock_and_destroy();
    queue.roundtrip(&mut locker)?;
    Ok(())
}
