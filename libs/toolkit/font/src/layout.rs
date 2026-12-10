use crate::Font;

/// Largest supported pixel size.
const MAX_PX: f32 = 1024.;

const ELLIPSIS: &str = "…";

/// Shaping precision: positions come back in 1/`SUBUNITS` font design units.
const SUBUNITS: f32 = 64.;

/// Prepared weight and size. Reuse across lines in the same style.
pub struct Face<'a> {
    pub(crate) font: &'a Font,
    /// Pixel size of one em; positive and at most `MAX_PX`.
    pub(crate) px: f32,
    pub(crate) weight: u16,
    /// Normalized variation coordinates for `weight`, one per `fvar` axis.
    pub(crate) coords: Vec<f32>,
    /// The font at this weight, in the shaping library.
    instance: harfrust::Font,
    /// Features beyond the font's defaults: `tnum` on request; glyph-count changes off.
    features: Vec<harfrust::Feature>,
}

impl<'a> Face<'a> {
    pub fn new(font: &'a Font, px: f32, weight: u16, tabular: bool) -> Option<Self> {
        if !(0.0..=MAX_PX).contains(&px) || px == 0. {
            return None;
        }

        let coords = font.coords(weight)?;
        let instance = font
            .shaper
            .instance_builder()
            .normalized_coords(
                coords
                    .iter()
                    .map(|&c| harfrust::font::NormalizedCoord::from_f32(c)),
            )
            .build();
        let feature =
            |tag: &[u8; 4], value| harfrust::Feature::new(harfrust::Tag::new(tag), value, ..);
        // One glyph per character: no ligatures, composition or mark placement.
        let mut features: Vec<_> = [
            b"liga", b"clig", b"calt", b"ccmp", b"locl", b"rlig", b"rclt", b"mark", b"mkmk",
        ]
        .iter()
        .map(|tag| feature(tag, 0))
        .collect();

        if tabular {
            features.push(feature(b"tnum", 1));
        }

        Some(Self {
            font,
            px,
            weight,
            instance,
            features,
            coords,
        })
    }

    /// Pixels per font design unit.
    #[inline]
    pub(crate) fn scale(&self) -> f32 {
        self.px / self.font.units as f32
    }
}

/// A positioned glyph in a laid-out line.
#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    /// Index of the face in the layout's face list.
    pub face: usize,
    pub id: u16,
    /// Pen position in pixels from the line start, after kerning.
    pub x: f32,
    pub advance: f32,
}

#[derive(Default, Debug)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
}

/// Horizontal single-line text layout over a primary face and its fallbacks.
pub struct Layout<'a> {
    faces: Vec<Face<'a>>,
}

impl<'a> Layout<'a> {
    /// Ordered primary and fallback faces.
    pub fn new(faces: Vec<Face<'a>>) -> Option<Self> {
        (!faces.is_empty()).then_some(Self { faces })
    }

    pub fn face(&self, index: usize) -> Option<&Face<'a>> {
        self.faces.get(index)
    }

    /// The first face covering `ch` and its glyph, or `.notdef` in the primary face.
    #[inline]
    fn find_glyph(&self, ch: char) -> (usize, u16) {
        self.faces
            .iter()
            .enumerate()
            .find_map(|(index, face)| Some((index, face.font.glyph(ch)?)))
            .unwrap_or((0, 0))
    }

    /// Shape the first line of `text` with the library, emitting one glyph per character.
    fn shape(&self, text: &str, mut emit: impl FnMut(Glyph)) -> f32 {
        let text = text.split('\n').next().unwrap_or("");
        let mut width = 0.;
        let mut start = 0;

        while start < text.len() {
            let first = text[start..].chars().next().unwrap();
            let (index, _) = self.find_glyph(first);
            // A run keeps one face and one script, as the shaping library expects.
            let mut script = None;
            let end = text[start..]
                .char_indices()
                .find(|&(_, ch)| {
                    let own = harfrust::unicode::script(ch as u32);
                    let weak = [
                        harfrust::Script::COMMON,
                        harfrust::Script::INHERITED,
                        harfrust::Script::UNKNOWN,
                    ]
                    .contains(&own);
                    let split = self.find_glyph(ch).0 != index
                        || (!weak && script.is_some_and(|s| s != own));
                    script = script.or((!weak).then_some(own));
                    split
                })
                .map_or(text.len(), |(at, _)| start + at);

            width += self.shape_run(index, &text[start..end], width, &mut emit);
            start = end;
        }

        width
    }

    /// Shape one run in a single face; returns its width.
    fn shape_run(&self, index: usize, run: &str, origin: f32, emit: &mut impl FnMut(Glyph)) -> f32 {
        let face = &self.faces[index];
        // Sub-unit precision: the library rounds to whole scaled units.
        let scale = face.scale() / SUBUNITS;
        let shaper = harfrust::ShaperFont::new(&face.instance)
            .with_scale(face.font.units as i32 * SUBUNITS as i32);
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(run);
        buffer.guess_segment_properties();
        buffer.set_direction(harfrust::Direction::LeftToRight);

        let options = harfrust::ShapeOptions::new().features(&face.features);
        let ok = harfrust::shape(&shaper, &mut buffer, options).is_ok();
        let (infos, positions) = (buffer.glyph_infos(), buffer.glyph_positions());
        let mut width = 0.;

        if ok && infos.len() == run.chars().count() {
            for (info, position) in infos.iter().zip(positions) {
                let step = scale * position.x_advance as f32;
                // The glyph itself; kerning moves the next pen position.
                let advance =
                    scale * shaper.glyph_h_advance(harfrust::GlyphId::new(info.glyph_id)) as f32;
                emit(Glyph {
                    face: index,
                    id: info.glyph_id as u16,
                    x: origin + width + scale * position.x_offset as f32,
                    advance,
                });
                width += step;
            }

            return width;
        }

        // Substitutions changed the glyph count: lay out unshaped glyphs.
        for ch in run.chars() {
            let id = face.font.glyph(ch).unwrap_or(0);
            let advance = scale * shaper.glyph_h_advance(harfrust::GlyphId::new(id as u32)) as f32;
            emit(Glyph {
                face: index,
                id,
                x: origin + width,
                advance,
            });
            width += advance;
        }

        width
    }

    pub fn line(&self, text: &str) -> Line {
        let mut line = Line::default();
        line.width = self.shape(text, |glyph| line.glyphs.push(glyph));

        line
    }

    pub fn measure(&self, text: &str) -> f32 {
        self.shape(text, |_| {})
    }

    pub fn ellipsize(&self, text: &str, width: f32) -> String {
        let text = text.lines().next().unwrap_or("");

        if self.measure(text) <= width {
            return text.into();
        }

        self.truncate(text, width)
    }

    /// The longest prefix of `text` that fits `width` with an ellipsis appended.
    fn truncate(&self, text: &str, width: f32) -> String {
        let ellipsis = self.line(ELLIPSIS).glyphs[0];

        if width.is_nan() || ellipsis.advance > width {
            return String::new();
        }

        // Glyph ends bound the candidates; shaping the candidate settles kerning
        // against the ellipsis.
        let ends: Vec<usize> = text
            .char_indices()
            .zip(self.line(text).glyphs)
            .filter(|(_, glyph)| glyph.x + glyph.advance + ellipsis.advance <= width)
            .map(|((index, ch), _)| index + ch.len_utf8())
            .collect();
        let mut end = 0;

        for &candidate in ends.iter().rev() {
            if self.measure(&format!("{}{ELLIPSIS}", &text[..candidate])) <= width {
                end = candidate;
                break;
            }
        }

        let mut result = text[..end].to_owned();
        result.push_str(ELLIPSIS);

        result
    }

    /// Break text into at most `max_lines` lines of `width`, at whitespace
    /// where possible. The last line is ellipsized when text remains.
    pub fn wrap(&self, text: &str, width: f32, max_lines: usize) -> Vec<String> {
        let mut result: Vec<String> = Vec::new();

        if max_lines == 0 || text.is_empty() || width.is_nan() || width < 0. {
            return result;
        }

        for paragraph in text.split('\n') {
            let mut rest = paragraph;

            loop {
                if result.len() == max_lines {
                    let last = result.last_mut().unwrap();
                    *last = self.truncate(last, width);
                    return result;
                }

                let line = self.line(rest);

                if line.width <= width {
                    result.push(rest.to_owned());
                    break;
                }

                let cut = break_index(rest, line, width);

                if cut == 0 {
                    // Not even one character fits: drop it and emit an empty line.
                    let first = rest.chars().next().unwrap();
                    rest = &rest[first.len_utf8()..];
                    result.push(String::new());
                } else {
                    result.push(rest[..cut].trim_end().to_owned());
                    rest = rest[cut..].trim_start();
                }

                if rest.is_empty() {
                    break;
                }
            }
        }

        result
    }
}

/// Byte index to break an overflowing line at.
///
/// Prefers the last whitespace seen up to the first overflowing glyph, and
/// otherwise the end of the last glyph that fits.
fn break_index(text: &str, line: Line, width: f32) -> usize {
    let mut fit_end = 0;
    let mut word_break = None;

    for ((index, ch), glyph) in text.char_indices().zip(line.glyphs) {
        if ch.is_whitespace() && index > 0 {
            word_break = Some(index)
        }

        if glyph.x + glyph.advance > width {
            break;
        }

        fit_end = index + ch.len_utf8();
    }

    word_break.unwrap_or(fit_end)
}
