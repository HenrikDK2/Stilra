use crate::{config::Config, widgets::Rect};
use shared_font::{Face, Font, FontIndex, GlyphCache, Layout};
use shared_raster::{Canvas, Color, Mask};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Style {
    Mode,
    Workspace,
    Time,
    DrawerTime,
    Date,
}

impl Style {
    fn size(self) -> i32 {
        match self {
            Self::Mode | Self::Date => 10,
            Self::Workspace => 12,
            Self::Time => 20,
            Self::DrawerTime => 46,
        }
    }
}

pub struct Label {
    mask: Mask,
    pixels: i32,
}

impl Label {
    pub fn width(&self) -> i32 {
        self.mask.width as i32
    }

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

        Some(Self { mask, pixels })
    }
}

struct Family {
    name: String,
    mono: bool,
    fonts: Vec<Font>,
    has_fallbacks: bool,
}

impl Family {
    fn new(name: &str, mono: bool) -> Self {
        // Explicit files can render immediately. Discover system fallback faces
        // only if a label actually needs a glyph missing from that file.
        let fonts = std::path::Path::new(name)
            .is_file()
            .then(|| std::fs::read(name).ok().and_then(Font::parse))
            .flatten()
            .into_iter()
            .collect();
        Self {
            name: name.into(),
            mono,
            fonts,
            has_fallbacks: false,
        }
    }

    fn for_label(&mut self, text: &str, index: &mut Option<FontIndex>) -> &[Font] {
        if !self.has_fallbacks
            && !text
                .chars()
                .all(|ch| self.fonts.iter().any(|font| font.glyph(ch).is_some()))
        {
            let index = index.get_or_insert_with(FontIndex::discover);

            if index.resolve(&self.name, "Regular").is_none() {
                eprintln!("panel: font '{}' unavailable; using fallback", self.name);
            }

            self.fonts = index.panel_fonts(&self.name, self.mono);
            self.has_fallbacks = true;
        }

        &self.fonts
    }
}

pub struct Text {
    body: Family,
    mono: Family,
    index: Option<FontIndex>,
    glyphs: GlyphCache,
    labels: BTreeMap<(Style, i32), BTreeMap<String, Option<Label>>>,
}

impl Text {
    /// Return a UTF-8 boundary that fits the line without shaping the unbounded title.
    pub fn line_end(&mut self, text: &str, style: Style, rect: Rect, scale: i32) -> usize {
        let mut boundaries = [0; 97];
        let mut count = 0;

        for (start, ch) in text.char_indices().take(96) {
            count += 1;
            boundaries[count] = start + ch.len_utf8();
        }

        let fits = |end: &usize| {
            self.label(&text[..*end], style, rect.h, scale)
                .is_none_or(|label| label.width() <= rect.w * scale)
        };

        let first_wide = boundaries[1..=count].partition_point(fits);

        boundaries[first_wide.max(usize::from(count > 0))]
    }

    pub fn shortened(
        &mut self,
        text: &str,
        style: Style,
        rect: Rect,
        scale: i32,
    ) -> Option<&Label> {
        let end = self.line_end(text, style, rect, scale);

        if end == text.len() {
            return self.label(text, style, rect.h, scale);
        }

        let ellipsis = (self.label("…", style, rect.h, scale)?.width() + scale - 1) / scale;
        let available = Rect::new(rect.x, rect.y, rect.w - ellipsis, rect.h);
        let end = self.line_end(&text[..end], style, available, scale);
        let mut bytes = [0; 96 * 4 + 3];
        bytes[..end].copy_from_slice(&text.as_bytes()[..end]);
        bytes[end..end + 3].copy_from_slice("…".as_bytes());
        self.label(
            std::str::from_utf8(&bytes[..end + 3]).unwrap(),
            style,
            rect.h,
            scale,
        )
    }

    pub fn new(config: &Config) -> Self {
        Self {
            body: Family::new(&config.font, false),
            mono: Family::new(&config.mono, true),
            index: None,
            glyphs: GlyphCache::new(192),
            labels: BTreeMap::new(),
        }
    }

    pub fn label(&mut self, text: &str, style: Style, height: i32, scale: i32) -> Option<&Label> {
        let pixels = (style.size() * scale).min(height * scale);

        if pixels <= 0 {
            return None;
        }

        // A succession of output scales or status values must not grow the label
        // cache for the lifetime of the panel. Every entry can be reshaped.
        if self.labels.len() >= 32 && !self.labels.contains_key(&(style, pixels)) {
            self.labels.clear();
        }

        let labels = self.labels.entry((style, pixels)).or_default();

        if !labels.contains_key(text) {
            if labels.len() >= 256 {
                labels.clear();
            }

            let fonts = if style == Style::Mode {
                &mut self.body
            } else {
                &mut self.mono
            };
            labels.insert(
                text.to_string(),
                Label::shape(
                    text,
                    fonts.for_label(text, &mut self.index),
                    pixels,
                    &mut self.glyphs,
                ),
            );
        }

        labels[text].as_ref()
    }
}

impl Label {
    pub fn draw(&self, canvas: &mut Canvas<'_>, rect: Rect, color: u32, scale: i32) {
        let left = rect.x * scale + (rect.w * scale - self.mask.width as i32) / 2;
        let baseline = rect.y * scale + (rect.h * scale + self.pixels * 3 / 4) / 2;
        canvas.composite(
            &self.mask,
            left,
            baseline - self.pixels,
            Color::from_rgba(color),
        );
    }
}
