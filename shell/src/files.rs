//! Pictures that reach us as bytes, written out because Amane draws from
//! paths, and icon names turned into paths.

use std::{
    collections::HashMap,
    env, fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use amane::Service;

/// In the runtime directory: memory, only ours, and gone at logout.
pub fn runtime_dir() -> PathBuf {
    let base = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    base.join("tezzeret-shell")
}

pub fn write_private(name: &str, data: &[u8]) -> io::Result<PathBuf> {
    let dir = runtime_dir();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let path = dir.join(name);
    let mut options = fs::OpenOptions::new();
    let mut file = options
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(data)?;
    Ok(path)
}

/// Every icon apps bring along, by name. Going through the folders takes a
/// moment, so that happens on the service's own thread.
#[derive(Default)]
pub struct Icons(HashMap<String, PathBuf>);

impl Service for Icons {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {
        loop {
            let found = all_icons();
            if Self::read().0 != found {
                Self::write().0 = found;
            }
            // For what gets installed later.
            thread::sleep(Duration::from_secs(300));
        }
    }
}

impl Icons {
    /// The file for a name, or for what is a path or `file://` link already.
    pub fn find(&self, name: &str) -> Option<PathBuf> {
        let name = name.strip_prefix("file://").unwrap_or(name);
        if name.starts_with('/') {
            return Path::new(name).exists().then(|| name.into());
        }
        self.0.get(name).cloned()
    }
}

fn all_icons() -> HashMap<String, PathBuf> {
    let mut all = HashMap::new();
    for dir in data_dirs() {
        for (folder, depth) in [("icons/hicolor", 3), ("pixmaps", 0), ("icons/Adwaita", 3)] {
            let mut best = HashMap::new();
            collect(&dir.join(folder), depth, 0, &mut best);
            // Earlier folders win, whatever the size.
            for (name, (_, path)) in best {
                all.entry(name).or_insert(path);
            }
        }
    }
    all
}

/// The best file for a name in the folder a tray item says its icons are in.
pub fn icon_in(folder: &str, name: &str) -> Option<PathBuf> {
    if folder.is_empty() || name.is_empty() {
        return None;
    }
    let mut best = HashMap::new();
    collect(Path::new(folder), 4, 0, &mut best);
    best.remove(name).map(|(_, path)| path)
}

fn data_dirs() -> Vec<PathBuf> {
    let home = env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let home = home.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".local/share")));
    let system = env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(system.split(':').map(PathBuf::from))
        .collect()
}

/// SVG over PNG, then the biggest: everything is drawn small enough to shrink.
/// Themes keep sizes in folder names, like 48x48/apps/name.png.
fn collect(dir: &Path, depth: u32, size: u32, best: &mut HashMap<String, (u32, PathBuf)>) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        // Follows links, which is all there is in a Nix profile.
        if path.is_dir() {
            if depth > 0 {
                let folder = entry.file_name().to_string_lossy().into_owned();
                let own = folder.split('x').next().and_then(|s| s.parse().ok());
                collect(&path, depth - 1, own.unwrap_or(size), best);
            }
            continue;
        }
        let bonus = match path.extension().and_then(|e| e.to_str()) {
            Some("svg") => 10_000,
            Some("png") => 0,
            _ => continue,
        };
        let Some(name) = path.file_stem().and_then(|n| n.to_str()) else {
            continue;
        };
        let score = size + bonus;
        if best.get(name).is_none_or(|(other, _)| *other < score) {
            best.insert(name.to_owned(), (score, path));
        }
    }
}

/// A PNG of raw pixels, named after them so a changed icon is a new file:
/// Amane keeps pictures by path.
pub fn argb_png(width: u32, height: u32, argb: &[u8]) -> Option<PathBuf> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let len = usize::try_from(width.checked_mul(height)?.checked_mul(4)?).ok()?;
    if len == 0 || argb.len() != len {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    (width, argb).hash(&mut hasher);
    let name = format!("icon-{:016x}.png", hasher.finish());
    let path = runtime_dir().join(&name);
    if path.exists() {
        return Some(path);
    }

    let rgba: Vec<u8> = argb
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[a, r, g, b]| [*r, *g, *b, *a])
        .collect();
    write_private(&name, &rgba_png(width, height, &rgba)?).ok()
}

pub fn rgba_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(rgba).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_sharpest_icon() {
        let dir = env::temp_dir().join(format!("tezzeret-icons-{}", std::process::id()));
        for path in [
            "16x16/apps/a.png",
            "64x64/apps/a.png",
            "scalable/apps/b.svg",
            "64x64/apps/b.png",
        ] {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        assert_eq!(
            icon_in(dir.to_str().unwrap(), "a"),
            Some(dir.join("64x64/apps/a.png"))
        );
        assert_eq!(
            icon_in(dir.to_str().unwrap(), "b"),
            Some(dir.join("scalable/apps/b.svg"))
        );
        assert_eq!(icon_in(dir.to_str().unwrap(), "c"), None);
        fs::remove_dir_all(dir).unwrap();
    }
}
