//! Clipboard history. Amane has one, but it also keeps what password managers
//! mark as secret, and only knows text.

use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
};

use amane::Service;

use crate::files;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clip {
    Text(String),
    /// A PNG in the runtime directory, gone with the entry.
    Image(PathBuf),
}

#[derive(Default)]
pub struct History {
    /// Newest first.
    clips: Vec<Clip>,
}

const TEXT: &str = "text/plain;charset=utf-8";
const IMAGE: &str = "image/png";
/// Set by 1Password, KeePassXC and friends on what shouldn't be remembered.
const SECRET: &str = "x-kde-passwordManagerHint";

impl Clip {
    pub const MAX_BYTES: usize = 32 << 20;

    /// Which of the offered types to ask for, if any.
    pub fn wanted(offered: &[String]) -> Option<&'static str> {
        let has = |kind: &str| offered.iter().any(|o| o == kind);
        if has(SECRET) {
            return None;
        }
        [TEXT, "UTF8_STRING", "text/plain", IMAGE]
            .into_iter()
            .find(|kind| has(kind))
    }

    pub fn new(kind: &str, data: Vec<u8>) -> Option<Self> {
        if data.is_empty() || data.len() > Self::MAX_BYTES {
            return None;
        }
        if kind == IMAGE {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!("clip-{}.png", NEXT.fetch_add(1, Ordering::Relaxed));
            return files::write_private(&name, &data).ok().map(Self::Image);
        }
        let text = String::from_utf8(data).ok()?;
        (!text.trim().is_empty()).then_some(Self::Text(text))
    }

    pub fn matches(&self, query: &str) -> bool {
        match self {
            Self::Text(text) => text.to_lowercase().contains(query),
            Self::Image(_) => query.is_empty() || "image".contains(query),
        }
    }

    /// Puts it back on the clipboard. `wl-copy` stays around to serve it.
    pub fn copy(self) {
        thread::spawn(move || match self {
            Self::Text(text) => copy_text(&text),
            Self::Image(path) => {
                if let Ok(file) = File::open(path) {
                    let _ = Command::new("wl-copy")
                        .args(["--type", IMAGE])
                        .stdin(file)
                        .status();
                }
            }
        });
    }
}

pub fn copy_text(text: &str) {
    let child = Command::new("wl-copy")
        .args(["--type", TEXT])
        .stdin(Stdio::piped())
        .spawn();
    if let Ok(mut child) = child {
        // Dropping the pipe is what ends the text.
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

impl Service for History {
    fn new() -> Self {
        Self::default()
    }

    // `Desktop` fills it.
    fn listen() {}
}

impl History {
    const MAX: usize = 100;

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    pub fn add(&mut self, clip: Clip) {
        // The same thing again moves up instead of showing twice.
        if let Some(at) = self.clips.iter().position(|old| same(old, &clip)) {
            let old = self.clips.remove(at);
            forget(&old);
        }
        self.clips.insert(0, clip);
        for old in self.clips.drain(self.clips.len().min(Self::MAX)..) {
            forget(&old);
        }
    }

    pub fn clear(&mut self) {
        for old in self.clips.drain(..) {
            forget(&old);
        }
    }
}

fn same(a: &Clip, b: &Clip) -> bool {
    match (a, b) {
        (Clip::Image(a), Clip::Image(b)) => read(a) == read(b),
        _ => a == b,
    }
}

fn read(path: &Path) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

fn forget(clip: &Clip) {
    if let Clip::Image(path) = clip {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Clip {
        Clip::Text(s.to_owned())
    }

    #[test]
    fn secrets_are_never_asked_for() {
        let offered = [TEXT.to_owned(), SECRET.to_owned()];
        assert_eq!(Clip::wanted(&offered), None);
        assert_eq!(Clip::wanted(&offered[..1]), Some(TEXT));
    }

    #[test]
    fn copying_again_moves_up() {
        let mut history = History::default();
        for s in ["a", "b", "a"] {
            history.add(text(s));
        }
        assert_eq!(history.clips(), [text("a"), text("b")]);
    }

    #[test]
    fn history_is_bounded() {
        let mut history = History::default();
        for n in 0..History::MAX + 5 {
            history.add(text(&n.to_string()));
        }
        assert_eq!(history.clips().len(), History::MAX);
        assert_eq!(history.clips()[0], text("104"));
    }
}
