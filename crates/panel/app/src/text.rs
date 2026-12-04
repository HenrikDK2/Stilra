use crate::{config::Config, widgets::Rect};
use shared_font::{Face, Font, FontIndex, GlyphCache, Layout};
use shared_raster::{Canvas, Color, Mask};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Mode,
    Workspace,
    Time,
    Date,
}

impl Style {
    fn size(self) -> i32 {
        match self {
            Self::Mode | Self::Date => 10,
            Self::Workspace => 12,
            Self::Time => 20,
        }
    }
}

struct Label {
    mask: Mask,
    baseline: i32,
}

impl Label {
    fn shape(text: &str, fonts: &[Font], pixels: i32, glyphs: &mut GlyphCache) -> Option<Self> {
        let faces = fonts
            .iter()
            .filter_map(|font| Face::new(font, pixels as f32, 600, true));
        let layout = Layout::new(faces.collect())?;
        let line = layout.line(text);
        let width = line.width.ceil() as usize + 2;
        let height = (pixels * 2) as usize;
        let mut mask = Mask::new(width, height);

        for glyph in line.glyphs {
            let face = layout.face(glyph.face)?;
            let bitmap = glyphs.get(face, glyph.id, 0, true)?;
            let left = 1 + glyph.x.round() as i32 + bitmap.left;
            let top = pixels + bitmap.top;
            for row in 0..bitmap.mask.height {
                let y = top + row as i32;
                if !(0..height as i32).contains(&y) {
                    continue;
                }
                for column in 0..bitmap.mask.width {
                    let x = left + column as i32;
                    if (0..width as i32).contains(&x) {
                        let source = bitmap.mask.pixels[row * bitmap.mask.width + column];
                        let dest = &mut mask.pixels[y as usize * width + x as usize];
                        *dest = dest.saturating_add(source);
                    }
                }
            }
        }

        Some(Self {
            mask,
            baseline: pixels,
        })
    }
}

pub struct Text {
    body: Vec<Font>,
    mono: Vec<Font>,
    glyphs: GlyphCache,
    labels: BTreeMap<(Style, i32), BTreeMap<String, Option<Label>>>,
}

impl Text {
    pub fn new(config: &Config) -> Self {
        let index = FontIndex::discover();
        Self {
            body: index.panel_fonts(&config.font, false),
            mono: index.panel_fonts(&config.mono, true),
            glyphs: GlyphCache::new(192),
            labels: BTreeMap::new(),
        }
    }

    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        rect: Rect,
        color: u32,
        scale: i32,
    ) {
        let pixels = (style.size() * scale).min(rect.h * scale);
        if pixels <= 0 {
            return;
        }
        let labels = self.labels.entry((style, pixels)).or_default();
        if !labels.contains_key(text) {
            let fonts = if style == Style::Mode {
                &self.body
            } else {
                &self.mono
            };
            labels.insert(
                text.to_string(),
                Label::shape(text, fonts, pixels, &mut self.glyphs),
            );
        }
        if let Some(label) = &labels[text] {
            let x = rect.x * scale + (rect.w * scale - label.mask.width as i32) / 2;
            let baseline = rect.y * scale + (rect.h * scale + pixels * 3 / 4) / 2;
            canvas.composite(
                &label.mask,
                x,
                baseline - label.baseline,
                Color::from_rgba(color),
            );
        }
    }
}
