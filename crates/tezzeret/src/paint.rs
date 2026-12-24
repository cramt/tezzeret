//! Drawing tab bars into shared memory.

use std::{fs::File, io::Write, os::fd::AsFd};

use cosmic_text::{
    Attrs, Buffer, Color, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping,
    SwashCache, Wrap,
};
use rustix::fs::{MemfdFlags, memfd_create};

use crate::config::{Colour, Theme};

const PADDING: i32 = 10;
const STRIPE: i32 = 2;

pub struct Painter {
    fonts: FontSystem,
    glyphs: SwashCache,
    theme: Theme,
}

/// Everything a painted bar depends on: equal means no need to repaint.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub width: i32,
    pub height: i32,
    pub scale: i32,
    pub titles: Vec<String>,
    pub active: usize,
    pub focused: bool,
}

impl Bar {
    /// Which tab is at `x`.
    pub fn tab_at(&self, x: f64) -> usize {
        let count = self.titles.len();
        let at = x / f64::from(self.width.max(1)) * count as f64;
        (at.max(0.0) as usize).min(count - 1)
    }

    fn tab(&self, i: usize) -> (i32, i32) {
        let edge = |i: usize| self.width * self.scale * i as i32 / self.titles.len() as i32;
        (edge(i), edge(i + 1))
    }
}

/// Premultiplied `ARGB8888`, `width * scale` wide.
pub struct Pixels {
    pub width: i32,
    pub height: i32,
    data: Vec<u8>,
}

impl Pixels {
    fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            data: vec![0; (width * height * 4) as usize],
        }
    }

    pub fn stride(&self) -> i32 {
        self.width * 4
    }

    pub fn len(&self) -> i32 {
        self.data.len() as i32
    }

    /// The compositor maps this; we only ever write it once.
    pub fn into_memfd(self) -> std::io::Result<impl AsFd> {
        let mut file = File::from(memfd_create("tezzeret-tabs", MemfdFlags::CLOEXEC)?);
        file.write_all(&self.data)?;
        Ok(file)
    }

    fn fill(&mut self, (x0, x1): (i32, i32), (y0, y1): (i32, i32), c: Colour) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.blend(x, y, c, 255);
            }
        }
    }

    fn blend(&mut self, x: i32, y: i32, c: Colour, alpha: u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let at = ((y * self.width + x) * 4) as usize;
        let alpha = u32::from(alpha);
        for (old, new) in self.data[at..at + 4].iter_mut().zip([c.b, c.g, c.r, 255]) {
            *old = ((u32::from(new) * alpha + u32::from(*old) * (255 - alpha)) / 255) as u8;
        }
    }
}

fn mix(a: Colour, b: Colour, percent: u16) -> Colour {
    let m = |a: u8, b: u8| ((u16::from(a) * (100 - percent) + u16::from(b) * percent) / 100) as u8;
    Colour {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
    }
}

impl Painter {
    pub fn new(theme: Theme) -> Self {
        Self {
            fonts: FontSystem::new(),
            glyphs: SwashCache::new(),
            theme,
        }
    }

    pub fn paint(&mut self, bar: &Bar) -> Pixels {
        let Theme {
            accent,
            background,
            foreground,
            ..
        } = self.theme;
        let mut out = Pixels::new(bar.width * bar.scale, bar.height * bar.scale);
        let height = out.height;
        for (i, title) in bar.titles.iter().enumerate() {
            let (x0, x1) = bar.tab(i);
            let is_active = i == bar.active;
            let fill = if is_active {
                mix(background, foreground, 15)
            } else {
                background
            };
            out.fill((x0, x1), (0, height), fill);
            if i > 0 {
                let line = mix(background, foreground, 25);
                out.fill((x0, x0 + bar.scale), (0, height), line);
            }
            if is_active {
                let line = if bar.focused {
                    accent
                } else {
                    mix(background, foreground, 40)
                };
                out.fill((x0, x1), (0, STRIPE * bar.scale), line);
            }
            let ink = if is_active {
                foreground
            } else {
                mix(foreground, background, 35)
            };
            self.write(&mut out, title, (x0, x1), bar.scale, ink);
        }
        out
    }

    fn write(
        &mut self,
        out: &mut Pixels,
        text: &str,
        (x0, x1): (i32, i32),
        scale: i32,
        ink: Colour,
    ) {
        let size = self.theme.font_size * scale as f32;
        let line = size * 1.3;
        let room = x1 - x0 - 2 * PADDING * scale;
        if room <= 0 {
            return;
        }
        let family = match self.theme.font.as_str() {
            "sans-serif" => Family::SansSerif,
            "monospace" => Family::Monospace,
            name => Family::Name(name),
        };
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, line));
        buffer.set_wrap(Wrap::None);
        buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)));
        buffer.set_size(Some(room as f32), Some(line));
        buffer.set_text(text, &Attrs::new().family(family), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let top = ((out.height as f32 - line) / 2.0).round() as i32 + scale / 2;
        let left = x0 + PADDING * scale;
        buffer.draw(
            &mut self.fonts,
            &mut self.glyphs,
            Color::rgb(ink.r, ink.g, ink.b),
            |x, y, w, h, c| {
                let (r, g, b, a) = c.as_rgba_tuple();
                for dy in 0..h as i32 {
                    for dx in 0..w as i32 {
                        if x + dx < room {
                            out.blend(left + x + dx, top + y + dy, Colour { r, g, b }, a);
                        }
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_find_their_tab() {
        let bar = Bar {
            width: 300,
            height: 24,
            scale: 1,
            titles: vec!["a".into(), "b".into(), "c".into()],
            active: 0,
            focused: true,
        };
        assert_eq!(bar.tab_at(0.0), 0);
        assert_eq!(bar.tab_at(150.0), 1);
        assert_eq!(bar.tab_at(299.9), 2);
        assert_eq!(bar.tab_at(300.0), 2);
        assert_eq!(bar.tab_at(-1.0), 0);
    }
}
