//! Emoji as pictures. Amane draws letters in one colour, so these come out of
//! the colour font once and stay in the cache directory.

use std::{
    collections::HashMap,
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
};

use amane::Service;
use anyhow::Context;
use emojis::Emoji;
use swash::{
    FontRef,
    scale::{Render, ScaleContext, Source, StrikeWith, image::Content},
    shape::ShapeContext,
};

use crate::{config::theme, files};

const SIZE: f32 = 56.0;

/// Filled the first time something shows emoji.
#[derive(Default)]
pub struct Faces {
    paths: HashMap<&'static str, PathBuf>,
    /// Everything the font has is in `paths`.
    complete: bool,
}

impl Service for Faces {
    fn new() -> Self {
        Self::default()
    }

    fn listen() {
        if let Err(e) = draw_all() {
            eprintln!("no emoji pictures: {e:#}");
        }
    }
}

impl Faces {
    pub fn get(&self, emoji: &Emoji) -> Option<&Path> {
        self.paths.get(emoji.as_str()).map(PathBuf::as_path)
    }

    pub fn is_missing(&self, emoji: &Emoji) -> bool {
        self.complete && !self.paths.contains_key(emoji.as_str())
    }
}

fn draw_all() -> anyhow::Result<()> {
    let name = &theme().emoji_font;
    let fontconfig = fontconfig::Fontconfig::new().context("no fontconfig")?;
    let font = fontconfig
        .find(name, None)
        .with_context(|| format!("no font {name:?}"))?;
    let data = fs::read(&font.path)?;
    let index = font.index.unwrap_or(0) & 0xffff;
    let font_ref = FontRef::from_index(&data, index as usize).context("unreadable font")?;

    // A new version of the font gets a new folder.
    let mut hasher = DefaultHasher::new();
    (&font.path, data.len(), SIZE.to_bits()).hash(&mut hasher);
    let cache = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let cache = cache
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").unwrap_or_default()).join(".cache"));
    let cache = cache
        .join("tezzeret-shell")
        .join(format!("emoji-{:016x}", hasher.finish()));
    fs::create_dir_all(&cache)?;

    let (mut shaping, mut scaling) = (ShapeContext::new(), ScaleContext::new());
    let mut batch = Vec::new();
    for emoji in emojis::iter() {
        let text = emoji.as_str();
        let code: Vec<_> = text
            .chars()
            .map(|c| format!("{:x}", u32::from(c)))
            .collect();
        let path = cache.join(format!("{}.png", code.join("-")));
        if !path.exists() {
            let Some(png) = draw(font_ref, text, &mut shaping, &mut scaling) else {
                continue;
            };
            // Renamed into place, so half a file is never taken for a picture.
            let partial = path.with_extension("tmp");
            fs::write(&partial, png)?;
            fs::rename(&partial, &path)?;
        }
        batch.push((text, path));
        // Every write redraws the picker.
        if batch.len() == 200 {
            Faces::write().paths.extend(batch.drain(..));
        }
    }
    let mut faces = Faces::write();
    faces.paths.extend(batch);
    faces.complete = true;
    Ok(())
}

fn draw(
    font: FontRef<'_>,
    text: &str,
    shaping: &mut ShapeContext,
    scaling: &mut ScaleContext,
) -> Option<Vec<u8>> {
    // Families, flags and skin tones are several characters that make one glyph.
    let mut shaper = shaping.builder(font).size(SIZE).build();
    shaper.add_str(text);
    let mut glyphs = Vec::new();
    shaper.shape_with(|cluster| glyphs.extend(cluster.glyphs.iter().map(|g| g.id)));
    glyphs.retain(|id| *id != 0);
    let glyph = *glyphs.first()?;

    let mut scaler = scaling.builder(font).size(SIZE).build();
    let sources = [
        Source::ColorOutline(0),
        Source::ColorBitmap(StrikeWith::BestFit),
    ];
    let image = Render::new(&sources).render(&mut scaler, glyph)?;
    if image.content != Content::Color {
        return None;
    }
    files::rgba_png(image.placement.width, image.placement.height, &image.data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skipped where the font isn't installed.
    #[test]
    fn sequences_are_one_picture() {
        let Some(font) =
            fontconfig::Fontconfig::new().and_then(|f| f.find("Noto Color Emoji", None).ok())
        else {
            return;
        };
        if font.name != "Noto Color Emoji" {
            return;
        }
        let data = fs::read(&font.path).unwrap();
        let font = FontRef::from_index(&data, 0).unwrap();
        let (mut shaping, mut scaling) = (ShapeContext::new(), ScaleContext::new());
        for emoji in ["😀", "👨‍👩‍👧", "🇩🇰", "👍🏽"] {
            assert!(
                draw(font, emoji, &mut shaping, &mut scaling).is_some(),
                "{emoji}"
            );
        }
    }
}
