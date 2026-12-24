//! Mice and keyboards. River leaves their settings to whoever asks, so this
//! asks for the few that make one session feel like the other.

use serde::Deserialize;
use tracing::warn;
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, event_created_child};

use crate::{
    river::{
        river_input_device_v1::{self, RiverInputDeviceV1},
        river_input_manager_v1::{self, RiverInputManagerV1},
        river_libinput_config_v1::{self, RiverLibinputConfigV1},
        river_libinput_device_v1::{self, AccelProfile, AccelProfiles, RiverLibinputDeviceV1},
        river_libinput_result_v1::{self, RiverLibinputResultV1},
    },
    wm::App,
};

/// What isn't set stays the way river has it.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InputSettings {
    pub repeat: Option<Repeat>,
    pub acceleration: Option<Acceleration>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    /// Keys per second.
    rate: u16,
    /// Milliseconds.
    delay: u16,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Acceleration {
    profile: Profile,
    speed: Speed,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Profile {
    Flat,
    Adaptive,
}

/// From -1 to 1, the way libinput wants it.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(try_from = "f64")]
struct Speed(f64);

impl TryFrom<f64> for Speed {
    type Error = String;

    fn try_from(speed: f64) -> Result<Self, String> {
        if (-1.0..=1.0).contains(&speed) {
            Ok(Self(speed))
        } else {
            Err(format!("speed {speed} is not between -1 and 1"))
        }
    }
}

impl Dispatch<RiverInputManagerV1, ()> for App {
    fn event(
        app: &mut Self,
        _: &RiverInputManagerV1,
        event: river_input_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // River ignores this for anything that isn't a keyboard.
        if let river_input_manager_v1::Event::InputDevice { id } = event
            && let Some(Repeat { rate, delay }) = app.input_settings().repeat
        {
            id.set_repeat_info(rate.into(), delay.into());
        }
    }

    event_created_child!(App, RiverInputManagerV1, [
        river_input_manager_v1::EVT_INPUT_DEVICE_OPCODE => (RiverInputDeviceV1, ()),
    ]);
}

impl Dispatch<RiverInputDeviceV1, ()> for App {
    fn event(
        _: &mut Self,
        device: &RiverInputDeviceV1,
        event: river_input_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let river_input_device_v1::Event::Removed = event {
            device.destroy();
        }
    }
}

impl Dispatch<RiverLibinputConfigV1, ()> for App {
    fn event(
        _: &mut Self,
        _: &RiverLibinputConfigV1,
        _: river_libinput_config_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(App, RiverLibinputConfigV1, [
        river_libinput_config_v1::EVT_LIBINPUT_DEVICE_OPCODE => (RiverLibinputDeviceV1, ()),
    ]);
}

impl Dispatch<RiverLibinputDeviceV1, ()> for App {
    fn event(
        app: &mut Self,
        device: &RiverLibinputDeviceV1,
        event: river_libinput_device_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use river_libinput_device_v1::Event;
        match event {
            Event::Removed => device.destroy(),
            // Keyboards support none, and are left alone.
            Event::AccelProfilesSupport {
                profiles: WEnum::Value(supported),
            } => {
                let Some(Acceleration { profile, speed }) = app.input_settings().acceleration
                else {
                    return;
                };
                let (profile, needs) = match profile {
                    Profile::Flat => (AccelProfile::Flat, AccelProfiles::Flat),
                    Profile::Adaptive => (AccelProfile::Adaptive, AccelProfiles::Adaptive),
                };
                if supported.contains(needs) {
                    device.set_accel_profile(profile, qh, "acceleration profile");
                    device.set_accel_speed(speed.0.to_ne_bytes().to_vec(), qh, "speed");
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<RiverLibinputResultV1, &'static str> for App {
    fn event(
        _: &mut Self,
        _: &RiverLibinputResultV1,
        event: river_libinput_result_v1::Event,
        what: &&'static str,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            river_libinput_result_v1::Event::Success => {}
            refusal => warn!("a device didn't take its {what}: {refusal:?}"),
        }
    }
}
