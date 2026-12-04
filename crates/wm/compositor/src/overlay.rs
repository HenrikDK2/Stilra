mod font;
use wm_core::layout::Rect;
pub struct Banner {
    pub rect: Rect,
    pixels: Vec<[u8; 4]>,
}

impl Banner {
    pub fn new(w: i32, h: i32, errors: &[String]) -> Self {
        Self::build(w, h, errors, None)
    }

    pub fn message(w: i32, h: i32, text: &str) -> Self {
        Self::build(w, h, &[], Some(text))
    }

    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    fn build(w: i32, h: i32, errors: &[String], message: Option<&str>) -> Self {
        let scale = if w > 2560 { 3 } else { 2 };
        let pad = 8 * scale;
        let cols = ((w * 7 / 10 - 2 * pad) / (6 * scale)).max(1) as usize;
        let capacity = ((h - 3 * pad) / (10 * scale)).max(1) as usize;
        let bright = [231, 237, 240, 255];
        let dim = [177, 174, 170, 255];
        let mut rows = Vec::new();
        let wrap = |rows: &mut Vec<Vec<_>>, text: &str, color, accent: std::ops::Range<usize>| {
            let mut row = Vec::new();

            for (i, ch) in text.chars().enumerate() {
                if row.len() == cols {
                    rows.push(std::mem::take(&mut row));
                }

                row.push((
                    ch,
                    if accent.contains(&i) {
                        [90, 191, 255, 255]
                    } else {
                        color
                    },
                ));
            }

            rows.push(row);
        };

        let n = errors.len();
        let plural = if n == 1 { "" } else { "s" };
        wrap(
            &mut rows,
            message.unwrap_or(&format!(
                "Config has {n} problem{plural}. wm keeps the last working config. Fix and save."
            )),
            bright,
            0..0,
        );

        for (i, error) in errors.iter().enumerate() {
            let mut group = vec![Vec::new()];
            let mut lines = error.lines();
            let header = lines.next().unwrap_or_default();
            let header = header.split_once(": ").map_or(header, |(loc, _)| {
                &header[loc.rfind('/').map_or(0, |pos| pos + 1)..]
            });
            wrap(&mut group, header, bright, 0..0);

            if let Some(source) = lines.next() {
                let underline = lines.next().unwrap_or_default();
                wrap(
                    &mut group,
                    source,
                    dim,
                    underline.find('^').unwrap_or(0)..underline.len(),
                );
            }

            for line in lines {
                wrap(&mut group, line, bright, 0..0);
            }

            if i == 8 || rows.len() + group.len() + usize::from(i + 1 < n) > capacity {
                if i == 0 {
                    rows.extend(group);
                    rows.truncate(capacity.saturating_sub(1));
                }

                wrap(&mut rows, &format!("+{} more", n - i), bright, 0..0);
                break;
            }

            rows.extend(group);
        }

        let width =
            (rows.iter().map(Vec::len).max().unwrap_or(0) as i32 * 6 * scale + 2 * pad).min(w);
        let rect = Rect::new(
            (w - width) / 2,
            pad.min(h / 4),
            width,
            (rows.len() as i32 * 10 * scale + 2 * pad).min(h - pad.min(h / 4)),
        );
        let mut pixels = vec![[40, 33, 30, 255]; (rect.w * rect.h) as usize];

        for (row, cells) in rows.into_iter().enumerate() {
            for (col, (ch, color)) in cells.into_iter().enumerate() {
                let ch = if ch.is_ascii_graphic() || ch == ' ' {
                    ch
                } else {
                    '?'
                };

                for (y, bits) in font::GLYPHS[ch as usize - 32].iter().enumerate() {
                    for x in 0..5 {
                        if bits & (16 >> x) == 0 {
                            continue;
                        }

                        let left = (8 + (col * 6 + x) as i32) * scale;
                        let top = (8 + (row * 10 + y) as i32) * scale;

                        for py in top..(top + scale).min(rect.h) {
                            if left < rect.w {
                                let row = (py * rect.w) as usize;
                                pixels[row + left as usize
                                    ..row + (left + scale).min(rect.w) as usize]
                                    .fill(color);
                            }
                        }
                    }
                }
            }
        }

        Self { rect, pixels }
    }

    pub fn paint(&self, frame: &mut [u8], w: i32, damage: Rect) {
        let r = self.rect.clip(damage);

        for y in r.y..r.y + r.h {
            let src = (((y - self.rect.y) * self.rect.w + r.x - self.rect.x) * 4) as usize;
            let dst = ((y * w + r.x) * 4) as usize;
            let len = r.w as usize * 4;

            if len > 0 {
                frame[dst..dst + len].copy_from_slice(&self.pixels.as_flattened()[src..src + len])
            }
        }
    }
}
