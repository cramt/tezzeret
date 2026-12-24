//! The bits about this machine Amane has no service for.

use std::{env, fs, process::Command, thread, time::Duration};

use amane::Service;

#[derive(Default, PartialEq)]
pub struct System {
    pub user: String,
    pub host: String,
    minutes_up: u64,
    /// Used and total KiB of the root filesystem.
    pub disk: Option<(u64, u64)>,
    pub celsius: Option<u8>,
}

impl Service for System {
    fn new() -> Self {
        Self::look()
    }

    // Not `update`, which would keep the windows waiting while it looks.
    fn listen() {
        loop {
            thread::sleep(Duration::from_secs(10));
            let now = Self::look();
            if *Self::read() != now {
                *Self::write() = now;
            }
        }
    }
}

impl System {
    fn look() -> Self {
        let line = |path: &str| {
            fs::read_to_string(path)
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        let up = line("/proc/uptime");
        let seconds = up.split('.').next().and_then(|s| s.parse::<u64>().ok());
        Self {
            user: env::var("USER").unwrap_or_default(),
            host: line("/proc/sys/kernel/hostname"),
            minutes_up: seconds.unwrap_or(0) / 60,
            disk: disk(),
            celsius: celsius(),
        }
    }

    pub fn uptime(&self) -> String {
        let (days, hours, minutes) = (
            self.minutes_up / 1440,
            self.minutes_up / 60 % 24,
            self.minutes_up % 60,
        );
        match (days, hours) {
            (0, 0) => format!("{minutes} min"),
            (0, _) => format!("{hours} h {minutes} min"),
            _ => format!("{days} d {hours} h"),
        }
    }
}

fn disk() -> Option<(u64, u64)> {
    let df = Command::new("df")
        .args(["-k", "--output=used,size", "/"])
        .output()
        .ok()?;
    let text = String::from_utf8(df.stdout).ok()?;
    let mut numbers = text.lines().nth(1)?.split_whitespace().map(str::parse);
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

/// The processor's own sensor, whichever driver it has.
fn celsius() -> Option<u8> {
    let sensors = fs::read_dir("/sys/class/hwmon")
        .ok()?
        .flatten()
        .map(|e| e.path());
    let cpu = sensors.into_iter().find(|path| {
        let name = fs::read_to_string(path.join("name")).unwrap_or_default();
        ["k10temp", "coretemp", "zenpower"].contains(&name.trim())
    })?;
    let milli: u32 = fs::read_to_string(cpu.join("temp1_input"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    u8::try_from(milli / 1000).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uptimes() {
        let up = |minutes_up| {
            System {
                minutes_up,
                ..System::default()
            }
            .uptime()
        };
        assert_eq!([up(5), up(65), up(1500)], ["5 min", "1 h 5 min", "1 d 1 h"]);
    }
}
