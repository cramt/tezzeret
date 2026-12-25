use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    str::FromStr,
    sync::LazyLock,
};

use anyhow::{Context, bail};
use cosmic_tree::{Axis, Gaps};
use serde::Deserialize;

use crate::{
    action::Action, desk::Settings, input::InputSettings, river::river_seat_v1::Modifiers,
};

/// COSMIC's shortcuts, minus the ones for parts of its desktop.
const DEFAULT_BINDINGS: &[(&str, &str)] = &[
    ("Super+Alt+Escape", "exit"),
    ("Super+q", "close"),
    ("Alt+F4", "close"),
    ("Super+u", "focus out"),
    ("Super+i", "focus in"),
    ("Super+0", "workspace last"),
    ("Super+Shift+0", "move-to-workspace last"),
    ("Super+o", "toggle-orientation"),
    ("Super+s", "toggle-stacking"),
    ("Super+y", "toggle-tiling"),
    ("Super+g", "toggle-floating"),
    ("Super+x", "swap"),
    ("Super+m", "maximize"),
    ("Super+F11", "fullscreen"),
    ("Super+r", "resize outwards"),
    ("Super+Shift+r", "resize inwards"),
    ("Super+t", "spawn foot"),
];

const ARROWS: [(&str, &str, &str, &str); 4] = [
    ("Left", "h", "left", "previous"),
    ("Down", "j", "down", "next"),
    ("Up", "k", "up", "previous"),
    ("Right", "l", "right", "next"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct KeyCombo {
    pub modifiers: u32,
    pub keysym: u32,
}

impl KeyCombo {
    /// Volume, brightness, playback: the ones that should also work while the
    /// screen is locked.
    pub fn is_media_key(self) -> bool {
        (0x1008_0000..0x1009_0000).contains(&self.keysym)
    }
}

impl FromStr for KeyCombo {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> anyhow::Result<Self> {
        let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default();
        let mut modifiers = Modifiers::empty();
        for part in parts {
            modifiers |= match part.to_ascii_lowercase().as_str() {
                "super" | "logo" | "mod4" => Modifiers::Mod4,
                "shift" => Modifiers::Shift,
                "ctrl" | "control" => Modifiers::Ctrl,
                "alt" | "mod1" => Modifiers::Mod1,
                other => bail!("no modifier called {other:?} in {s:?}"),
            };
        }
        Ok(Self {
            modifiers: modifiers.bits(),
            keysym: keysym(key).with_context(|| format!("no key called {key:?} in {s:?}"))?,
        })
    }
}

fn is_bare_super(combo: &str) -> bool {
    matches!(
        combo.trim().to_ascii_lowercase().as_str(),
        "super" | "logo" | "mod4"
    )
}

/// xkbcommon's names in lower case, without needing libxkbcommon for them.
static KEYSYMS: LazyLock<HashMap<String, u32>> = LazyLock::new(|| {
    let mut names = HashMap::new();
    for raw in (0x20..0x1_0000).chain(0x1008_0000..0x1009_0000) {
        // They come as `XK_Left`, and `XF86XK_AudioMute` for XF86AudioMute.
        if let Some(name) = xkeysym::Keysym::new(raw).name() {
            let name = match name.split_once("XK_") {
                Some((vendor, name)) => format!("{vendor}{name}"),
                None => name.into(),
            };
            names.entry(name.to_ascii_lowercase()).or_insert(raw);
        }
    }
    names
});

fn keysym(name: &str) -> Option<u32> {
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_graphic() => Some(u32::from(c.to_ascii_lowercase())),
        _ => KEYSYMS.get(&name.to_ascii_lowercase()).copied(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl TryFrom<String> for Colour {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        let hex = s.strip_prefix('#').unwrap_or(&s);
        match (hex.len(), u32::from_str_radix(hex, 16)) {
            (6, Ok(n)) => {
                let [_, r, g, b] = n.to_be_bytes();
                Ok(Self { r, g, b })
            }
            _ => Err(format!("{s:?} is not a #rrggbb colour")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkspaceLayout {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GapSizes {
    outer: u16,
    inner: u16,
}

impl Default for GapSizes {
    fn default() -> Self {
        Self { outer: 0, inner: 8 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    pub accent: Colour,
    pub background: Colour,
    pub foreground: Colour,
    pub font: String,
    pub font_size: f32,
    /// Width of the line around the focused window.
    pub active_hint: u16,
}

impl Default for Theme {
    fn default() -> Self {
        let colour = |r, g, b| Colour { r, g, b };
        Self {
            accent: colour(0x63, 0xd0, 0xdf),
            background: colour(0x1b, 0x1b, 0x1b),
            foreground: colour(0xe7, 0xe7, 0xe7),
            font: "sans-serif".into(),
            font_size: 13.0,
            active_hint: 3,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    gaps: GapSizes,
    theme: Theme,
    workspace_layout: WorkspaceLayout,
    focus_follows_pointer: bool,
    pointer_follows_focus: bool,
    /// How long windows take to slide into place. 0 is no sliding.
    animation_ms: u16,
    startup: Vec<String>,
    input: InputSettings,
    /// On top of the defaults. An empty string takes one away, and `Super`
    /// on its own is for tapping it.
    bindings: BTreeMap<String, String>,
}

impl Default for File {
    fn default() -> Self {
        Self {
            gaps: GapSizes::default(),
            theme: Theme::default(),
            workspace_layout: WorkspaceLayout::Vertical,
            focus_follows_pointer: false,
            pointer_follows_focus: false,
            animation_ms: 200,
            startup: Vec::new(),
            input: InputSettings::default(),
            bindings: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub settings: Settings,
    pub theme: Theme,
    pub focus_follows_pointer: bool,
    pub pointer_follows_focus: bool,
    pub animation: std::time::Duration,
    pub startup: Vec<String>,
    pub input: InputSettings,
    pub bindings: BTreeMap<KeyCombo, Action>,
    /// What tapping Super does.
    pub super_tap: Option<Action>,
}

fn default_bindings() -> anyhow::Result<BTreeMap<KeyCombo, Action>> {
    let mut all: Vec<(String, String)> = DEFAULT_BINDINGS
        .iter()
        .map(|(k, a)| ((*k).into(), (*a).into()))
        .collect();
    for n in 1..=9 {
        all.push((format!("Super+{n}"), format!("workspace {n}")));
        all.push((format!("Super+Shift+{n}"), format!("move-to-workspace {n}")));
    }
    for (arrow, letter, dir, step) in ARROWS {
        for key in [arrow, letter] {
            all.push((format!("Super+{key}"), format!("focus {dir}")));
            all.push((format!("Super+Shift+{key}"), format!("move {dir}")));
            all.push((format!("Super+Ctrl+{key}"), format!("workspace {step}")));
            all.push((
                format!("Super+Shift+Ctrl+{key}"),
                format!("move-to-workspace {step}"),
            ));
            all.push((format!("Super+Alt+{key}"), format!("output {dir}")));
            all.push((
                format!("Super+Shift+Alt+{key}"),
                format!("move-to-output {dir}"),
            ));
        }
    }
    all.iter()
        .map(|(k, a)| Ok((k.parse()?, a.parse()?)))
        .collect()
}

impl Config {
    /// `None` is for no file: all defaults.
    pub fn parse(text: Option<&str>) -> anyhow::Result<Self> {
        let file: File = toml::from_str(text.unwrap_or_default())?;
        let mut bindings = default_bindings()?;
        let mut super_tap = None;
        for (combo, action) in &file.bindings {
            if is_bare_super(combo) {
                super_tap = Some(action)
                    .filter(|a| !a.trim().is_empty())
                    .map(|a| a.parse())
                    .transpose()?;
                continue;
            }
            let combo: KeyCombo = combo.parse()?;
            if action.trim().is_empty() {
                bindings.remove(&combo);
            } else {
                bindings.insert(combo, action.parse()?);
            }
        }
        Ok(Self {
            settings: Settings {
                gaps: Gaps {
                    outer: file.gaps.outer.into(),
                    inner: file.gaps.inner.into(),
                },
                border: file.theme.active_hint.into(),
                workspace_axis: match file.workspace_layout {
                    WorkspaceLayout::Vertical => Axis::Column,
                    WorkspaceLayout::Horizontal => Axis::Row,
                },
            },
            theme: file.theme,
            focus_follows_pointer: file.focus_follows_pointer,
            animation: std::time::Duration::from_millis(file.animation_ms.into()),
            pointer_follows_focus: file.pointer_follows_focus,
            startup: file.startup,
            input: file.input,
            bindings,
            super_tap,
        })
    }

    pub fn load(path: Option<PathBuf>) -> anyhow::Result<Self> {
        let given = path.is_some();
        let path = path.or_else(default_path);
        let text = match &path {
            Some(p) => match std::fs::read_to_string(p) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && !given => None,
                Err(e) => return Err(e).with_context(|| format!("reading {}", p.display())),
            },
            None => None,
        };
        Self::parse(text.as_deref())
            .with_context(|| format!("in {}", path.unwrap_or_default().display()))
    }
}

fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))?;
    Some(base.join("tezzeret/config.toml"))
}

#[cfg(test)]
mod tests {
    use cosmic_tree::Direction;

    use super::*;

    fn combo(s: &str) -> KeyCombo {
        s.parse().unwrap()
    }

    #[test]
    fn defaults_are_cosmics() {
        let c = Config::parse(None).unwrap();
        assert_eq!(
            c.bindings[&combo("Super+Shift+Left")],
            Action::Move(Direction::Left)
        );
        assert_eq!(c.bindings[&combo("Super+u")], Action::SelectOut);
        assert_eq!(combo("super+left").keysym, 0xff51);
        assert_eq!(combo("Super+F11").keysym, 0xffc8);
        assert_eq!(combo("XF86AudioMute").keysym, 0x1008_ff12);
    }

    #[test]
    fn bindings_add_replace_and_remove() {
        let c = Config::parse(Some(
            r##"
            workspace_layout = "horizontal"
            theme.accent = "#8b8683"
            [bindings]
            "Super+t" = "spawn ghostty"
            "Super+x" = ""
            "##,
        ))
        .unwrap();
        assert_eq!(
            c.bindings[&combo("Super+t")],
            Action::Spawn("ghostty".into())
        );
        assert!(!c.bindings.contains_key(&combo("Super+x")));
        assert_eq!(c.settings.workspace_axis, Axis::Row);
        assert_eq!(c.theme.accent.r, 0x8b);
    }

    #[test]
    fn super_alone_is_its_tap() {
        assert_eq!(Config::parse(None).unwrap().super_tap, None);
        let c = Config::parse(Some(r#"bindings.Super = "spawn fuzzel""#)).unwrap();
        assert_eq!(c.super_tap, Some(Action::Spawn("fuzzel".into())));
        let c = Config::parse(Some(r#"bindings.super = """#)).unwrap();
        assert_eq!(c.super_tap, None);
        assert!(
            Config::parse(Some(r#"bindings.Super = "clsoe""#))
                .unwrap_err()
                .to_string()
                .contains("clsoe")
        );
    }

    #[test]
    fn mistakes_are_named() {
        for (text, needle) in [
            ("gap = 1", "gap"),
            ("bindings.\"Super+q\" = \"clsoe\"", "clsoe"),
            ("bindings.\"Hyper+q\" = \"close\"", "hyper"),
            ("bindings.\"Super+Lefty\" = \"close\"", "Lefty"),
            ("theme.accent = \"blue\"", "blue"),
            (
                "input.acceleration = { profile = \"flat\", speed = 2.0 }",
                "between -1 and 1",
            ),
        ] {
            let error = format!("{:#}", Config::parse(Some(text)).unwrap_err());
            assert!(error.contains(needle), "{error}");
        }
    }
}
