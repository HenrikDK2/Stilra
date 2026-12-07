//! Font families and glyph rasterization into label masks.

use super::{Label, Style, Text};
use crate::look::{DEFAULT_FONT, DEFAULT_MONO};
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
        let families = &self.shaper.families;
        let fonts = families.body.fonts.iter().chain(&families.mono.fonts);

        match families.index.as_ref() {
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
                && self.name
                    != if self.mono {
                        DEFAULT_MONO
                    } else {
                        DEFAULT_FONT
                    }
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

struct Families {
    body: Family,
    mono: Family,
    index: Option<FontIndex>,
}

impl Families {
    fn for_text(&mut self, text: &str, style: Style) -> &[Font] {
        if !style.mono {
            return self.body.for_text(text, &mut self.index);
        }

        let warn_if_empty = !self.mono.has_fallbacks && self.mono.name == DEFAULT_MONO;
        let mono = self.mono.for_text(text, &mut self.index);

        if !mono.is_empty() {
            return mono;
        }

        let body = self.body.for_text(text, &mut self.index);

        if body.is_empty() && warn_if_empty {
            stilra_log::warn!(
                "font",
                requested = DEFAULT_MONO,
                "no usable mono or body font"
            );
        }

        body
    }
}

/// Fonts and glyph cache; turns text into coverage masks and measurements.
pub(super) struct Shaper {
    families: Families,
    glyphs: GlyphCache,
}

impl Shaper {
    pub(super) fn new(font: &str, mono: &str) -> Self {
        Self {
            families: Families {
                body: Family::new(font, false),
                mono: Family::new(mono, true),
                index: None,
            },
            glyphs: GlyphCache::new(GLYPH_CACHE),
        }
    }

    /// Explicit font files stay alone: no system scan for glyphs they lack.
    pub(super) fn without_fallback_discovery(&mut self) {
        self.families.body.discover_missing = false;
        self.families.mono.discover_missing = false;
    }

    /// Runs `measure` on a layout of `style` able to draw `text`.
    pub(super) fn with_layout<T>(
        &mut self,
        text: &str,
        style: Style,
        measure: impl FnOnce(&Layout<'_>) -> T,
    ) -> Option<T> {
        let fonts = self.families.for_text(text, style);

        layout(fonts, style).map(|layout| measure(&layout))
    }

    /// One line of `text` at `style`, baseline `style.px` rows below the top.
    pub(super) fn shape(&mut self, text: &str, style: Style) -> Option<Label> {
        if style.px <= 0 {
            return None;
        }

        let fonts = self.families.for_text(text, style);
        let layout = layout(fonts, style)?;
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
fn layout(fonts: &[Font], style: Style) -> Option<Layout<'_>> {
    let faces = fonts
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
