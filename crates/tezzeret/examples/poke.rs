//! Types and clicks into a running river, for testing.
//!
//! `poke down Super tap Left up Super move 100 200 press left release left`
//!
//! `run COMMAND` runs a shell command in between, with everything still held.
//!
//! Positions are absolute, in the coordinates of the whole layout, whose size
//! is `POKE_EXTENT` (default `2560x720`: two headless outputs side by side).

use std::{io::Write, os::fd::AsFd, thread::sleep, time::Duration};

use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_keyboard::KeymapFormat, wl_pointer::ButtonState, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

const KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes { include "evdev+aliases(qwerty)" };
    xkb_types { include "complete" };
    xkb_compat { include "complete" };
    xkb_symbols { include "pc+us+inet(evdev)" };
};"#;

/// Linux key codes, and the modifier bit where there is one.
const KEYS: &[(&str, u32, u32)] = &[
    ("Super", 125, 64),
    ("Shift", 42, 1),
    ("Ctrl", 29, 4),
    ("Alt", 56, 8),
    ("Left", 105, 0),
    ("Right", 106, 0),
    ("Up", 103, 0),
    ("Down", 108, 0),
    ("F11", 87, 0),
    ("Return", 28, 0),
    ("Escape", 1, 0),
    ("1", 2, 0),
    ("2", 3, 0),
    ("3", 4, 0),
    ("g", 34, 0),
    ("i", 23, 0),
    ("m", 50, 0),
    ("o", 24, 0),
    ("q", 16, 0),
    ("r", 19, 0),
    ("s", 31, 0),
    ("t", 20, 0),
    ("u", 22, 0),
    ("x", 45, 0),
    ("y", 21, 0),
];

#[derive(Default)]
struct State {
    seat: Option<WlSeat>,
    keyboards: Option<ZwpVirtualKeyboardManagerV1>,
    pointers: Option<ZwlrVirtualPointerManagerV1>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name, interface, ..
        } = event
        {
            match interface.as_str() {
                "wl_seat" => state.seat = Some(registry.bind(name, 1, qh, ())),
                "zwp_virtual_keyboard_manager_v1" => {
                    state.keyboards = Some(registry.bind(name, 1, qh, ()));
                }
                "zwlr_virtual_pointer_manager_v1" => {
                    state.pointers = Some(registry.bind(name, 1, qh, ()));
                }
                _ => {}
            }
        }
    }
}
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ZwpVirtualKeyboardManagerV1);
delegate_noop!(State: ZwpVirtualKeyboardV1);
delegate_noop!(State: ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ZwlrVirtualPointerV1);

fn main() -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let mut queue = connection.new_event_queue();
    let qh = queue.handle();
    let _registry = connection.display().get_registry(&qh, ());
    let mut state = State::default();
    queue.roundtrip(&mut state)?;

    let (Some(seat), Some(keyboards), Some(pointers)) =
        (&state.seat, &state.keyboards, &state.pointers)
    else {
        anyhow::bail!("no virtual input here");
    };
    let keyboard = keyboards.create_virtual_keyboard(seat, &qh, ());
    let mut keymap = std::fs::File::from(memfd_create("keymap", MemfdFlags::CLOEXEC)?);
    keymap.write_all(KEYMAP.as_bytes())?;
    keymap.write_all(&[0])?;
    keyboard.keymap(
        KeymapFormat::XkbV1.into(),
        keymap.as_fd(),
        KEYMAP.len() as u32 + 1,
    );
    let pointer = pointers.create_virtual_pointer(Some(seat), &qh, ());
    queue.roundtrip(&mut state)?;

    let extent = std::env::var("POKE_EXTENT").unwrap_or_else(|_| "2560x720".into());
    let (width, height) = extent.split_once('x').expect("WxH");
    let (width, height): (u32, u32) = (width.parse()?, height.parse()?);

    let mut time = 0;
    let mut held = 0;
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        time += 10;
        let mut arg = || words.next().unwrap_or_else(|| panic!("{word} what?"));
        match word.as_str() {
            "down" | "up" | "tap" => {
                let name = arg();
                let (_, code, bit) = KEYS
                    .iter()
                    .find(|(n, ..)| *n == name)
                    .unwrap_or_else(|| panic!("no key {name}"));
                if word != "up" {
                    keyboard.key(time, *code, 1);
                    held |= bit;
                    keyboard.modifiers(held, 0, 0, 0);
                }
                if word != "down" {
                    keyboard.key(time + 1, *code, 0);
                    held &= !bit;
                    keyboard.modifiers(held, 0, 0, 0);
                }
            }
            "move" => {
                let (x, y) = (arg().parse()?, arg().parse()?);
                pointer.motion_absolute(time, x, y, width, height);
                pointer.frame();
            }
            "press" | "release" => {
                let button = match arg().as_str() {
                    "left" => 0x110,
                    "right" => 0x111,
                    "middle" => 0x112,
                    other => panic!("no button {other}"),
                };
                let state = if word == "press" {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                pointer.button(time, button, state);
                pointer.frame();
            }
            "run" => {
                let status = std::process::Command::new("/bin/sh")
                    .args(["-c", &arg()])
                    .status()?;
                anyhow::ensure!(status.success(), "{status}");
            }
            "sleep" => sleep(Duration::from_millis(arg().parse()?)),
            other => panic!("can't {other}"),
        }
        queue.roundtrip(&mut state)?;
        sleep(Duration::from_millis(30));
    }
    Ok(())
}
