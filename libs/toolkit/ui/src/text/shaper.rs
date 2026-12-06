//! Font families and glyph rasterization into label masks.

use super::{Label, Style, Text};
use stilra_font::{Face, Font, FontIndex, GlyphCache, Layout};
use stilra_raster::Mask;

/// Glyph bitmaps kept across labels.
const GLYPH_CACHE: usize = 256;

impl Text {
    /// Bytes reserved for cached glyph coverage.
    pub fn glyph_bytes(&self) -> usize {
        self.shaper.glyphs.retained_bytes()
    }

    /// Bytes held by loaded font files, counting shared data once.
    pub fn font_bytes(&self) -> usize {
        let fonts = self.shaper.body.fonts.iter().chain(&self.shaper.mono.fonts);

        match self.shaper.index.as_ref() {
            Some(index) => index.retained_bytes(&fonts.collect::<Vec<_>>()),
            None => Font::retained_bytes(fonts),
        }
    }
}

/// One configured family: a font file or a family name, plus system fallbacks.
struct Family {
    name: String,
    mono: bool,
    fonts: Vec<Font>,
    has_fallbacks: bool,
    /// Scan system fonts when the configured file lacks a glyph; otherwise
    /// discovery only resolves a family name.
    discover_missing: bool,
}

impl Family {
    fn new(name: &str, mono: bool) -> Self {
        // An explicit file renders at once. System fallback faces are discovered
        // only when a label needs a glyph that file lacks.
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
            discover_missing: true,
        }
    }

    fn for_text(&mut self, text: &str, index: &mut Option<FontIndex>) -> &[Font] {
        let covered = text
            .chars()
            .all(|ch| self.fonts.iter().any(|font| font.glyph(ch).is_some()));

        let needs_discovery = if self.discover_missing {
            !covered
        } else {
            self.fonts.is_empty()
        };

        if !self.has_fallbacks && needs_discovery {
            let index = index.get_or_insert_with(FontIndex::discover);

            if self.fonts.is_empty()
                && self.name != crate::look::DEFAULT_FONT
                && index.resolve(&self.name, "Regular").is_none()
            {
                stilra_log::warn!("font", requested = self.name, "requested font unavailable");
            } else if !self.fonts.is_empty() {
                stilra_log::debug!("font", requested = self.name, "using fallback glyphs");
            }

            self.fonts = index.panel_fonts(&self.name, self.mono);
            self.has_fallbacks = true;
        }

        &self.fonts
    }
}

/// Fonts and glyph cache; turns text into coverage masks and measurements.
pub(super) struct Shaper {
    body: Family,
    mono: Family,
    index: Option<FontIndex>,
    glyphs: GlyphCache,
}

impl Shaper {
    pub(super) fn new(font: &str, mono: &str) -> Self {
        Self {
            body: Family::new(font, false),
            mono: Family::new(mono, true),
            index: None,
            glyphs: GlyphCache::new(GLYPH_CACHE),
        }
    }

    /// Explicit font files stay alone: no system scan for glyphs they lack.
    pub(super) fn without_fallback_discovery(&mut self) {
        self.body.discover_missing = false;
        self.mono.discover_missing = false;
    }

    /// Runs `measure` on a layout of `style` able to draw `text`.
    pub(super) fn with_layout<T>(
        &mut self,
        text: &str,
        style: Style,
        measure: impl FnOnce(&Layout<'_>) -> T,
    ) -> Option<T> {
        let family = if style.mono {
            &mut self.mono
        } else {
            &mut self.body
        };

        layout(family, &mut self.index, text, style).map(|layout| measure(&layout))
    }

    /// One line of `text` at `style`, baseline `style.px` rows below the top.
    pub(super) fn shape(&mut self, text: &str, style: Style) -> Option<Label> {
        if style.px <= 0 {
            return None;
        }

        let family = if style.mono {
            &mut self.mono
        } else {
            &mut self.body
        };
        let layout = layout(family, &mut self.index, text, style)?;
        let line = layout.line(text);
        let width = line.width.ceil() as usize + 2;
        let height = (style.px * 2) as usize;
        let mut mask = Mask::new(width, height);

        for glyph in line.glyphs {
            let face = layout.face(glyph.face)?;
            let quarter = (glyph.x * 4.).round() as i32;
            let phase = quarter.rem_euclid(4) as u8;
            let bitmap = self.glyphs.get(face, glyph.id, phase, false)?;
            let left = 1 + quarter.div_euclid(4) + bitmap.left;
            let top = style.px + bitmap.top;

            blend_glyph(&mut mask, &bitmap.mask, left, top);
        }

        Some(Label {
            mask,
            px: style.px,
            advance: line.width.ceil() as i32,
        })
    }
}

/// Faces of `family` at `style` that can draw `text`; `None` without any font.
fn layout<'a>(
    family: &'a mut Family,
    index: &mut Option<FontIndex>,
    text: &str,
    style: Style,
) -> Option<Layout<'a>> {
    let faces = family
        .for_text(text, index)
        .iter()
        .filter_map(|font| Face::new(font, style.px as f32, style.weight, true))
        .collect();

    Layout::new(faces)
}

/// Adds glyph coverage into `mask` with its top-left corner at `(left, top)`.
fn blend_glyph(mask: &mut Mask, glyph: &Mask, left: i32, top: i32) {
    for row in 0..glyph.height {
        let y = top + row as i32;

        if !(0..mask.height as i32).contains(&y) {
            continue;
        }

        for column in 0..glyph.width {
            let x = left + column as i32;

            if (0..mask.width as i32).contains(&x) {
                let source = glyph.pixels[row * glyph.width + column];
                let target = &mut mask.pixels[y as usize * mask.width + x as usize];

                *target = target.saturating_add(source);
            }
        }
    }
}
