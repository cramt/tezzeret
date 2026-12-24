//! `~/.config/tezzeret/shell.toml`. Everything has a default, and anything
//! misspelled is an error.

use std::{env, fs, path::PathBuf, sync::OnceLock};

use amane::Color;
use anyhow::Context;
use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub theme: Theme,
    pub bar: Bar,
    pub notifications: Notifications,
    /// Behind the lock screen.
    pub wallpaper: Option<PathBuf>,
    pub commands: Commands,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    pub surface: Hex,
    pub raised: Hex,
    pub outline: Hex,
    pub text: Hex,
    pub muted: Hex,
    pub accent: Hex,
    pub on_accent: Hex,
    pub font: String,
    /// Has to have the Nerd Font symbols.
    pub icon_font: String,
    pub emoji_font: String,
    /// Of the popups; the bar is solid.
    pub opacity: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    pub width: f32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Notifications {
    pub enable: bool,
    pub seconds: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Commands {
    pub logout: String,
    pub suspend: String,
    pub reboot: String,
    pub shutdown: String,
    pub screenshot: String,
    /// Runs apps that need a terminal; the app goes after it.
    pub terminal: String,
}

/// A colour that was checked when the file was read.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(try_from = "String")]
pub struct Hex(pub Color);

impl TryFrom<String> for Hex {
    type Error = String;

    fn try_from(hex: String) -> Result<Self, String> {
        let digits = hex.strip_prefix('#').unwrap_or_default();
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{hex:?} is not a colour like \"#1b1b1b\""));
        }
        Ok(Self(Color::from(hex.as_str())))
    }
}

impl Hex {
    const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(Color::rgb(r, g, b))
    }

    pub fn alpha(self, alpha: f32) -> Color {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color::rgba(self.0.red(), self.0.green(), self.0.blue(), a)
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            surface: Hex::new(0x1b, 0x1b, 0x1b),
            raised: Hex::new(0x49, 0x47, 0x48),
            outline: Hex::new(0x6d, 0x67, 0x67),
            text: Hex::new(0xaa, 0xa4, 0xa4),
            muted: Hex::new(0xae, 0xa9, 0xa6),
            accent: Hex::new(0x8b, 0x86, 0x83),
            on_accent: Hex::new(0x1b, 0x1b, 0x1b),
            font: "sans-serif".into(),
            icon_font: "Symbols Nerd Font".into(),
            emoji_font: "Noto Color Emoji".into(),
            opacity: 0.8,
        }
    }
}

impl Default for Bar {
    fn default() -> Self {
        Self { width: 34.0 }
    }
}

impl Default for Notifications {
    fn default() -> Self {
        Self {
            enable: true,
            seconds: 7,
        }
    }
}

impl Default for Commands {
    fn default() -> Self {
        Self {
            logout: "loginctl terminate-session \"$XDG_SESSION_ID\"".into(),
            suspend: "systemctl suspend".into(),
            reboot: "systemctl reboot".into(),
            shutdown: "systemctl poweroff".into(),
            screenshot: "region=$(slurp) && grim -g \"$region\" - | wl-copy --type image/png"
                .into(),
            terminal: "ghostty -e".into(),
        }
    }
}

static CONFIG: OnceLock<Config> = OnceLock::new();

impl Config {
    pub fn read(path: Option<PathBuf>) -> anyhow::Result<Self> {
        let explicit = path.is_some();
        let path = path.unwrap_or_else(|| {
            let base = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
            let base = base.unwrap_or_else(|| {
                PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".config")
            });
            base.join("tezzeret/shell.toml")
        });
        match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).with_context(|| path.display().to_string()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| path.display().to_string()),
        }
    }

    pub fn install(self) {
        let _ = CONFIG.set(self);
    }
}

/// Views are plain functions, so what they need to know is global.
pub fn config() -> &'static Config {
    CONFIG.get_or_init(Config::default)
}

pub fn theme() -> &'static Theme {
    &config().theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_is_the_defaults() {
        let example: Config = toml::from_str(include_str!("../config.example.toml")).unwrap();
        assert_eq!(format!("{example:?}"), format!("{:?}", Config::default()));
    }

    #[test]
    fn rejects_what_it_does_not_know() {
        assert!(toml::from_str::<Config>("[theme]\nacent = \"#ffffff\"").is_err());
        assert!(toml::from_str::<Config>("[theme]\naccent = \"red\"").is_err());
        let config: Config = toml::from_str("[theme]\naccent = \"#ff0000\"").unwrap();
        assert_eq!(config.theme.accent, Hex::new(255, 0, 0));
        assert_eq!(config.theme.text, Theme::default().text);
    }
}
