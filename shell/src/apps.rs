//! Finding and starting apps, and finding emoji.

use std::{env, fs, path::PathBuf, thread};

use amane::DesktopApp;
use emojis::Emoji;

use crate::config::config;

/// Best first: the start of the name, the start of a word in it, anywhere in
/// it, then the description. Alphabetical in between.
pub fn matching<'a>(apps: &'a [DesktopApp], query: &str) -> Vec<&'a DesktopApp> {
    let mut found: Vec<_> = apps
        .iter()
        .filter_map(|app| Some((rank(app.name(), app.description(), query)?, app)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, app)| app).collect()
}

fn rank(name: &str, description: Option<&str>, query: &str) -> Option<u8> {
    let name = name.to_lowercase();
    if name.starts_with(query) {
        Some(0)
    } else if name.split([' ', '-']).any(|word| word.starts_with(query)) {
        Some(1)
    } else if name.contains(query) {
        Some(2)
    } else {
        description
            .is_some_and(|d| d.to_lowercase().contains(query))
            .then_some(3)
    }
}

pub fn launch(app: DesktopApp) {
    // Looks through files, so not where drawing happens.
    thread::spawn(move || {
        if in_terminal(app.name()) {
            amane::spawn(&format!("{} {}", config().commands.terminal, app.exec()));
        } else {
            app.launch();
        }
    });
}

/// Amane doesn't say which apps only run in a terminal, like btop.
fn in_terminal(name: &str) -> bool {
    let dirs = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let home = env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"));
    let dirs = home.into_iter().chain(dirs.split(':').map(PathBuf::from));
    dirs.flat_map(|dir| {
        fs::read_dir(dir.join("applications"))
            .into_iter()
            .flatten()
            .flatten()
    })
    .filter_map(|entry| fs::read_to_string(entry.path()).ok())
    .find(|text| main_section(text).any(|line| line.strip_prefix("Name=") == Some(name)))
    .is_some_and(|text| main_section(&text).any(|line| line == "Terminal=true"))
}

/// Not the actions further down, which have names of their own.
fn main_section(entry: &str) -> impl Iterator<Item = &str> {
    let lines = entry
        .lines()
        .map(str::trim)
        .skip_while(|l| *l != "[Desktop Entry]")
        .skip(1);
    lines.take_while(|l| !l.starts_with('['))
}

pub fn emoji(query: &str) -> Vec<&'static Emoji> {
    if query.is_empty() {
        return emojis::iter().collect();
    }
    let hit = |e: &&Emoji| {
        let names = || std::iter::once(e.name()).chain(e.shortcodes());
        names().any(|n| n.to_lowercase().replace('_', " ").contains(query))
    };
    let mut found: Vec<_> = emojis::iter().filter(hit).collect();
    // "cat" is the cat before it's a "cat with tears of joy".
    found.sort_by_key(|e| match e.name() {
        name if name == query => 0,
        _ if e.shortcodes().any(|s| s == query) => 1,
        name if name.starts_with(query) => 2,
        _ => 3,
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_names_over_descriptions() {
        assert_eq!(rank("Zen Browser", Some("Web"), "zen"), Some(0));
        assert_eq!(rank("Zen Browser", Some("Web"), "bro"), Some(1));
        assert_eq!(rank("Zen Browser", Some("Web"), "row"), Some(2));
        assert_eq!(rank("Zen Browser", Some("Web"), "web"), Some(3));
        assert_eq!(rank("Zen Browser", None, "web"), None);
        assert_eq!(rank("Zen Browser", None, ""), Some(0));
    }

    #[test]
    fn exact_emoji_first() {
        assert_eq!(emoji("cat").first().map(|e| e.as_str()), Some("🐈"));
        assert_eq!(emoji("zzzz").len(), 0);
    }

    #[test]
    fn only_the_main_section_counts() {
        let entry = "[Desktop Entry]\nName=A\n[Desktop Action x]\nTerminal=true\n";
        assert_eq!(main_section(entry).collect::<Vec<_>>(), ["Name=A"]);
    }
}
