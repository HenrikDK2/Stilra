use crate::{Font, positioning};

/// Prepared weight and size. Reuse across lines in the same style.
pub struct Face<'a> {
    pub(crate) font: &'a Font,
    pub(crate) px: f32,
    pub(crate) weight: u16,
    pub(crate) coords: Vec<f32>,
    kern: Vec<&'a [u8]>,
    tabular: Vec<&'a [u8]>,
}

impl<'a> Face<'a> {
    pub fn new(font: &'a Font, px: f32, weight: u16, tabular: bool) -> Option<Self> {
        if !(0.0..=1024.).contains(&px) || px == 0. {
            return None;
        }
        let lookups = |table, feature| {
            font.table(table)
                .and_then(|t| positioning::lookups(t, feature))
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
}

#[derive(Clone, Copy, Debug)]
pub struct Glyph {
    pub face: usize,
    pub id: u16,
    pub x: f32,
    pub advance: f32,
}

#[derive(Default, Debug)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    pub width: f32,
}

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

    fn shape(&self, text: &str, mut emit: impl FnMut(Glyph)) -> f32 {
        let mut width = 0.;
        let mut previous = None;
        for ch in text.chars().take_while(|&ch| ch != '\n') {
            let (index, mut id) = self
                .faces
                .iter()
                .enumerate()
                .find_map(|(i, f)| Some((i, f.font.glyph(ch)?)))
                .unwrap_or((0, 0));
            let face = &self.faces[index];
            if ch.is_ascii_digit() {
                id = positioning::tabular(&face.tabular, id)
            }
            let scale = face.px / face.font.units as f32;
            if let Some((prev_face, prev_id)) = previous
                && prev_face == index
            {
                width += scale * face.font.kern(&face.kern, prev_id, id);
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

    fn truncate(&self, text: &str, width: f32) -> String {
        let ellipsis = self.line("…").glyphs[0];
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
        result.push('…');
        result
    }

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
                let mut end = 0;
                let mut word = None;
                for ((i, ch), g) in rest.char_indices().zip(line.glyphs) {
                    if ch.is_whitespace() && i > 0 {
                        word = Some(i)
                    }
                    if g.x + g.advance > width {
                        break;
                    }
                    end = i + ch.len_utf8();
                }
                let cut = word.unwrap_or(end);
                if cut == 0 {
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
