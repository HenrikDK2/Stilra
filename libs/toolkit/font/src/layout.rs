use crate::{Face, emoji, plan, text_units};

#[cfg(test)]
thread_local! {static SHAPED:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
const ELLIPSIS: &str = "…";

/// Shaping precision: positions come back in 1/`SUBUNITS` font design units.
const SUBUNITS: f32 = 64.;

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

/// Left-to-right, single-line layout over a primary face and its fallbacks.
///
/// Each Unicode scalar keeps a slot for prefix measurements and selection.
/// Non-color substitutions that change the glyph count fall back to individual
/// glyphs. A font covering Arabic or Hebrew does not provide bidirectional layout.
/// Runs and digits remain in logical order. Contextual joining, combining marks
/// and visual caret placement are unreliable for these scripts. Ellipses follow
/// a logical prefix, even when the language normally reads right-to-left.
pub struct Layout<'a> {
    faces: Vec<Face<'a>>,
    color: Option<usize>,
}

impl<'a> Layout<'a> {
    /// Ordered primary and fallback faces.
    pub fn new(faces: Vec<Face<'a>>) -> Option<Self> {
        let color = faces
            .iter()
            .position(|face| face.font.inner.color.is_some());
        (!faces.is_empty()).then_some(Self { faces, color })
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

    fn color_unit(&self, text: &str, first: char) -> Option<(usize, usize)> {
        let index = self.color?;
        if !emoji::emoji_candidate(first)
            && !text[first.len_utf8()..].starts_with(['\u{fe0f}', '\u{20e3}'])
        {
            return None;
        }
        self.faces[index].font.glyph(first)?;
        let len = emoji::unit_len(text, first);
        if text[first.len_utf8()..].starts_with('\u{fe0e}')
            || (len == first.len_utf8() && first < '\u{1f000}' && self.find_glyph(first).0 != index)
        {
            return None;
        }
        Some((index, len))
    }

    /// Shape the first line of `text` with the library, emitting one glyph per character.
    fn shape(&self, text: &str, mut emit: impl FnMut(Glyph)) -> f32 {
        let text = text.split('\n').next().unwrap_or("");
        let mut width = 0.;
        let mut start = 0;

        while start < text.len() {
            let first = text[start..].chars().next().expect("text is left");
            if let Some((index, len)) = self.color_unit(&text[start..], first) {
                width += self.shape_run(index, &text[start..start + len], width, &mut emit);
                start += len;
                continue;
            }
            let (index, _) = self.find_glyph(first);
            // A run keeps one face and one script, as the shaping library expects.
            let mut script = None;
            let end = text[start..]
                .char_indices()
                .find(|&(at, ch)| {
                    let own = harfrust::unicode::script(ch as u32);
                    let weak = [
                        harfrust::Script::COMMON,
                        harfrust::Script::INHERITED,
                        harfrust::Script::UNKNOWN,
                    ]
                    .contains(&own);
                    let split = (at != 0 && self.find_glyph(ch).0 != index)
                        || (at != 0 && self.color_unit(&text[start + at..], ch).is_some())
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
        #[cfg(test)]
        SHAPED.set(SHAPED.get() + run.chars().count());
        let face = &self.faces[index];
        // Sub-unit precision: the library rounds to whole scaled units.
        let scale = face.scale() / SUBUNITS;
        let shaper = harfrust::ShaperFont::new(&face.instance)
            .with_scale(face.font.inner.units as i32 * SUBUNITS as i32);
        // opt-switch: owner=lead since=2026-12-17
        let cached = stilra_sys::opt!("font-shape-plan-cache");
        let mut buffer = if cached {
            plan::take_buffer()
        } else {
            harfrust::Buffer::new()
        };
        buffer.push_str(run);
        buffer.guess_segment_properties();
        buffer.set_direction(harfrust::Direction::LeftToRight);

        let color = face.font.inner.color.is_some();
        let features = (!color).then(|| face.run_features(run));
        let features: &[harfrust::Feature] = features.as_deref().unwrap_or(&[]);
        let plan = cached.then(|| {
            stilra_sys::opt_active!("font-shape-plan-cache");
            face.font
                .inner
                .plans
                .get(&face.instance, buffer.script(), buffer.language(), features)
        });
        let options = harfrust::ShapeOptions::new()
            .features(features)
            .plan(plan.as_deref());
        let ok = harfrust::shape(&shaper, &mut buffer, options).is_ok();
        let (infos, positions) = (buffer.glyph_infos(), buffer.glyph_positions());
        let mut width = 0.;

        let count = run.chars().count();
        if ok && (infos.len() == count || (color && infos.len() < count)) {
            for (info, position) in infos.iter().zip(positions) {
                let step = scale * position.x_advance as f32;
                // The glyph itself; kerning moves the next pen position.
                let advance = if color || position.x_advance == 0 {
                    step
                } else {
                    scale * shaper.glyph_h_advance(harfrust::GlyphId::new(info.glyph_id)) as f32
                };
                emit(Glyph {
                    face: index,
                    id: info.glyph_id as u16,
                    x: origin + width + scale * position.x_offset as f32,
                    advance,
                });
                width += step;
            }

            // Keep the scalar-to-glyph indexing contract for wraps and selection.
            for _ in infos.len()..count {
                emit(Glyph {
                    face: index,
                    id: 0,
                    x: origin + width,
                    advance: 0.,
                });
            }

            if cached {
                plan::put_buffer(buffer);
            }

            return width;
        }

        if cached {
            plan::put_buffer(buffer);
        }

        // Substitutions changed the glyph count: lay out unshaped glyphs.
        for ch in run.chars() {
            // Reserve a scalar slot without drawing a hyphen or a missing glyph.
            let (id, advance) = if matches!(ch, '\u{ad}' | '\u{200b}') {
                (0, 0.)
            } else {
                let id = face.font.glyph(ch).unwrap_or(0);
                let advance = shaper.glyph_h_advance(harfrust::GlyphId::new(id as u32));
                (id, scale * advance as f32)
            };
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

        // Keep the boundary glyph as a candidate. Its advance can shrink
        // when shaped beside the ellipsis instead of its original neighbor.
        let ends: Vec<usize> = units_with_glyphs(text, self.line(text))
            .filter(|(_, _, glyph)| glyph.x + ellipsis.advance <= width)
            .map(|(index, unit, _)| index + unit.len())
            .collect();
        let mut end = 0;
        let mut buffer = String::with_capacity(text.len() + ELLIPSIS.len());

        for &candidate in ends.iter().rev() {
            buffer.clear();
            buffer.push_str(&text[..candidate]);
            buffer.push_str(ELLIPSIS);
            if self.measure(&buffer) <= width {
                end = candidate;
                break;
            }
        }

        let mut result = text[..end].to_owned();
        result.push_str(ELLIPSIS);

        result
    }

    // Expand geometrically by complete units. Keep the next unit for
    // kerning so a prefix boundary never decides the final break.
    fn wrap_prefix(&self, text: &str, width: f32) -> Line {
        let mut count = 16;
        loop {
            let Some((at, next)) = text_units(text).nth(count) else {
                return self.line(text);
            };

            let prefix = &text[..at + next.len()];
            let line = self.line(prefix);
            if prefix.len() == text.len()
                || (line.width > width
                    && line
                        .glyphs
                        .iter()
                        .take(prefix[..at].chars().count())
                        .any(|g| g.x + g.advance > width))
            {
                return line;
            }

            count = count.saturating_mul(2);
        }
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
                    let last = result.last_mut().expect("the limit is not zero");
                    *last = self.truncate(last, width);
                    return result;
                }

                let line = self.wrap_prefix(rest, width);

                if line.width <= width {
                    result.push(rest.to_owned());
                    break;
                }

                let cut = break_index(rest, line, width);

                if cut == 0 {
                    // Not even one character fits: drop it and emit an empty line.
                    let (_, first) = text_units(rest).next().expect("text is left");
                    rest = &rest[first.len()..];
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

fn units_with_glyphs(text: &str, line: Line) -> impl Iterator<Item = (usize, &str, Glyph)> {
    let mut glyphs = line.glyphs.into_iter();
    text_units(text)
        .map_while(move |(start, unit)| Some((start, unit, glyphs.nth(unit.chars().count() - 1)?)))
}

/// Byte index to break an overflowing line at.
///
/// Prefers the last whitespace seen up to the first overflowing glyph, and
/// otherwise the end of the last glyph that fits.
fn break_index(text: &str, line: Line, width: f32) -> usize {
    let mut fit_end = 0;
    let mut word_break = None;

    for (index, unit, glyph) in units_with_glyphs(text, line) {
        if unit.starts_with(char::is_whitespace) && index > 0 {
            word_break = Some(index)
        }

        if glyph.x + glyph.advance > width {
            break;
        }

        fit_end = index + unit.len();
    }

    word_break.unwrap_or(fit_end)
}

#[cfg(test)]
mod tests;
