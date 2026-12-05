use crate::{Font, positioning};

/// Largest supported pixel size.
const MAX_PX: f32 = 1024.;

const ELLIPSIS: &str = "…";

/// Prepared weight and size. Reuse across lines in the same style.
pub struct Face<'a> {
    pub(crate) font: &'a Font,
    /// Pixel size of one em; positive and at most `MAX_PX`.
    pub(crate) px: f32,
    pub(crate) weight: u16,
    /// Normalized variation coordinates for `weight`, one per `fvar` axis.
    pub(crate) coords: Vec<f32>,
    /// `GPOS` lookups of the `kern` feature.
    kern: Vec<&'a [u8]>,
    /// `GSUB` lookups of the `tnum` feature; empty unless tabular digits were requested.
    tabular: Vec<&'a [u8]>,
}

impl<'a> Face<'a> {
    pub fn new(font: &'a Font, px: f32, weight: u16, tabular: bool) -> Option<Self> {
        if !(0.0..=MAX_PX).contains(&px) || px == 0. {
            return None;
        }

        let lookups = |tag, feature| {
            font.table(tag)
                .and_then(|table| positioning::lookups(table, feature))
                .unwrap_or_default()
        };

        Some(Self {
            font,
            px,
            weight,
            coords: font.coords(weight)?,
            kern: lookups(b"GPOS", b"kern"),
            tabular: if tabular {
                lookups(b"GSUB", b"tnum")
            } else {
                Vec::new()
            },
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

    /// Lay out the first line of `text`, emitting each glyph, and return its width.
    fn shape(&self, text: &str, mut emit: impl FnMut(Glyph)) -> f32 {
        let mut width = 0.;
        let mut previous = None;

        for ch in text.chars().take_while(|&ch| ch != '\n') {
            let (index, mut id) = self.find_glyph(ch);
            let face = &self.faces[index];

            if ch.is_ascii_digit() {
                id = positioning::tabular(&face.tabular, id)
            }

            // Kerning applies only between glyphs of the same face.
            let scale = face.scale();

            if let Some((previous_face, previous_id)) = previous
                && previous_face == index
            {
                width += scale * face.font.kern(&face.kern, previous_id, id);
            }

            let advance = scale * face.font.advance_units(id, &face.coords);
            emit(Glyph {
                face: index,
                id,
                x: width,
                advance,
            });
            width += advance;
            previous = Some((index, id));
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

        let mut end = 0;

        for ((index, ch), glyph) in text.char_indices().zip(self.line(text).glyphs) {
            let face = &self.faces[glyph.face];

            let kerning = if glyph.face == ellipsis.face {
                face.font.kern(&face.kern, glyph.id, ellipsis.id) * face.px / face.font.units as f32
            } else {
                0.
            };

            if glyph.x + glyph.advance + kerning + ellipsis.advance <= width {
                end = index + ch.len_utf8();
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
