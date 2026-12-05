//! Text for GUI components: shaped labels cached as coverage masks, width
//! measuring and wrapping. Fonts load on first use.
use std::collections::HashMap;
use stilra_font::{Face, Font, FontIndex, GlyphCache, Layout};
use stilra_raster::{Canvas, Color, Mask};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Style {
    pub px: i32,
    pub weight: u16,
    pub mono: bool,
}

impl Style {
    pub const fn new(px: i32, weight: u16) -> Self {
        Self {
            px,
            weight,
            mono: false,
        }
    }

    pub const fn mono(px: i32) -> Self {
        Self {
            px,
            weight: 500,
            mono: true,
        }
    }

    /// Height of a line box.
    pub fn line(self) -> i32 {
        self.px * 14 / 10
    }
}

struct Label {
    mask: Mask,
    width: i32,
}

/// Label and wrap caches are bounded: past this many entries they restart.
const CACHE_LIMIT: usize = 512;

pub struct Text {
    names: [String; 2],
    fonts: [Option<Vec<Font>>; 2],
    index: Option<FontIndex>,
    glyphs: GlyphCache,
    labels: HashMap<(String, Style), Option<Label>>,
    wraps: HashMap<(String, Style, i32, usize), Vec<String>>,
}

impl Text {
    pub fn new(font: &str, mono: &str) -> Self {
        Self {
            names: [font.into(), mono.into()],
            fonts: [None, None],
            index: None,
            glyphs: GlyphCache::new(256),
            labels: HashMap::new(),
            wraps: HashMap::new(),
        }
    }

    fn fonts(&mut self, mono: bool) -> &[Font] {
        let slot = usize::from(mono);

        if self.fonts[slot].is_none() {
            // An explicit font file loads at once; only family names need discovery.
            let explicit = std::path::Path::new(&self.names[slot])
                .is_file()
                .then(|| std::fs::read(&self.names[slot]).ok().and_then(Font::parse))
                .flatten();
            let fonts = match explicit {
                Some(font) => vec![font],
                None => {
                    let index = self.index.get_or_insert_with(FontIndex::discover);

                    index.panel_fonts(&self.names[slot], mono)
                }
            };

            self.fonts[slot] = Some(fonts);
        }

        self.fonts[slot].as_deref().unwrap_or(&[])
    }

    fn with_layout<T>(&mut self, style: Style, run: impl FnOnce(&Layout<'_>) -> T) -> Option<T> {
        let fonts = self.fonts(style.mono);
        let faces = fonts
            .iter()
            .filter_map(|font| Face::new(font, style.px as f32, style.weight, true))
            .collect();

        Layout::new(faces).map(|layout| run(&layout))
    }

    pub fn measure(&mut self, text: &str, style: Style) -> i32 {
        self.label(text, style).map_or(0, |label| label.width)
    }

    /// At most `max_lines` lines of `width` pixels; the last is ellipsized.
    pub fn wrap(&mut self, text: &str, style: Style, width: i32, max_lines: usize) -> Vec<String> {
        let key = (text.to_owned(), style, width, max_lines);

        if let Some(lines) = self.wraps.get(&key) {
            return lines.clone();
        }

        let lines = self
            .with_layout(style, |layout| layout.wrap(text, width as f32, max_lines))
            .unwrap_or_default();

        if self.wraps.len() >= CACHE_LIMIT {
            self.wraps.clear();
        }

        self.wraps.insert(key, lines.clone());

        lines
    }

    /// One line cut to `width` with an ellipsis.
    pub fn ellipsize(&mut self, text: &str, style: Style, width: i32) -> String {
        self.wrap(text, style, width, 1).pop().unwrap_or_default()
    }

    fn label(&mut self, text: &str, style: Style) -> Option<&Label> {
        let key = (text.to_owned(), style);

        if !self.labels.contains_key(&key) {
            if self.labels.len() >= CACHE_LIMIT {
                self.labels.clear();
            }

            let label = self.shape(text, style);

            self.labels.insert(key.clone(), label);
        }

        self.labels[&key].as_ref()
    }

    fn shape(&mut self, text: &str, style: Style) -> Option<Label> {
        let mut glyphs = std::mem::replace(&mut self.glyphs, GlyphCache::new(0));
        let label = self.with_layout(style, |layout| {
            let line = layout.line(text);
            let width = line.width.ceil() as usize + 2;
            let height = style.line() as usize + style.px as usize / 2;
            let mut mask = Mask::new(width, height);
            let baseline = style.px + style.px / 8;

            for glyph in &line.glyphs {
                let Some(face) = layout.face(glyph.face) else {
                    continue;
                };

                let Some(bitmap) = glyphs.get(face, glyph.id, 0, true) else {
                    continue;
                };

                let left = 1 + glyph.x.round() as i32 + bitmap.left;
                let top = baseline + bitmap.top;

                blend_glyph(&mut mask, &bitmap.mask.pixels, bitmap.mask.width, left, top);
            }

            Label {
                mask,
                width: line.width.ceil() as i32,
            }
        });

        self.glyphs = glyphs;

        label
    }

    /// Draws one line with its box's top-left corner at `(x, y)`.
    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        (x, y): (i32, i32),
        rgba: u32,
    ) {
        if let Some(label) = self.label(text, style) {
            canvas.composite(&label.mask, x, y, Color::from_rgba(rgba));
        }
    }

    /// Draws a line horizontally centered on `center_x`.
    pub fn draw_centered(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        style: Style,
        (center_x, y): (i32, i32),
        rgba: u32,
    ) {
        let width = self.measure(text, style);

        self.draw(canvas, text, style, (center_x - width / 2, y), rgba);
    }
}

fn blend_glyph(mask: &mut Mask, source: &[u8], source_width: usize, left: i32, top: i32) {
    let rows = source.len() / source_width.max(1);

    for row in 0..rows {
        let y = top + row as i32;

        if !(0..mask.height as i32).contains(&y) {
            continue;
        }

        for column in 0..source_width {
            let x = left + column as i32;

            if (0..mask.width as i32).contains(&x) {
                let target = &mut mask.pixels[y as usize * mask.width + x as usize];

                *target = target.saturating_add(source[row * source_width + column]);
            }
        }
    }
}
