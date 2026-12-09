mod font;
use stilra_config::Theme;
use stilra_sys::opacity::{Backdrop, blend};
use wm_core::layout::Rect;
pub struct Banner {
    pub rect: Rect,
    pixels: Vec<[u8; 4]>,
    opaque: bool,
    generation: u64,
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Banner {
    /// Unique per built banner; a GPU copy of the pixels is current while it matches.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn is_opaque(&self) -> bool {
        self.opaque
    }

    /// Premultiplied ARGB texels, rows tightly packed (`rect.w` x `rect.h`).
    pub fn bytes(&self) -> &[u8] {
        self.pixels.as_flattened()
    }

    pub fn new(w: i32, h: i32, errors: &[String], theme: &Theme) -> Self {
        Self::build(w, h, errors, None, theme)
    }

    pub fn message(w: i32, h: i32, text: &str, theme: &Theme) -> Self {
        Self::build(w, h, &[], Some(text), theme)
    }

    fn build(w: i32, h: i32, errors: &[String], message: Option<&str>, theme: &Theme) -> Self {
        let scale = if w > 2560 { 3 } else { 2 };
        let pad = 8 * scale;
        let cols = ((w * 7 / 10 - 2 * pad) / (6 * scale)).max(1) as usize;
        let capacity = ((h - 3 * pad) / (10 * scale)).max(1) as usize;
        let background = theme.banner_background.premultiplied_argb().to_le_bytes();
        let ink = |color: stilra_color::Rgba| {
            let foreground = color.premultiplied_argb().to_le_bytes();
            let keep = 255 - u16::from(color.alpha);

            std::array::from_fn(|index| {
                foreground[index].saturating_add((u16::from(background[index]) * keep / 255) as u8)
            })
        };

        let bright = ink(theme.banner_text);
        let dim = ink(theme.banner_muted);
        let highlight = ink(theme.banner_accent);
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
                        highlight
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

        Self {
            rect,
            pixels: rasterize(rows, rect, scale, background),
            opaque: background[3] == 255,
            generation: GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn paint(&self, frame: &mut [u8], w: i32, damage: Rect) {
        let r = self.rect.clip(damage);

        for y in r.y..r.y + r.h {
            let src = (((y - self.rect.y) * self.rect.w + r.x - self.rect.x) * 4) as usize;
            let dst = ((y * w + r.x) * 4) as usize;
            let len = r.w as usize * 4;

            if len == 0 {
                continue;
            }

            let target = &mut frame[dst..dst + len];

            if self.opaque {
                target.copy_from_slice(&self.pixels.as_flattened()[src..src + len]);
            } else {
                blend(
                    target.as_chunks_mut::<4>().0,
                    &self.pixels[src / 4..(src + len) / 4],
                    Backdrop::Frame,
                    100,
                    true,
                );
            }
        }
    }
}

#[expect(
    clippy::excessive_nesting,
    reason = "quality backlog: flatten nested branches"
)]
fn rasterize(
    rows: Vec<Vec<(char, [u8; 4])>>,
    rect: Rect,
    scale: i32,
    background: [u8; 4],
) -> Vec<[u8; 4]> {
    let mut pixels = vec![background; (rect.w * rect.h) as usize];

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
                            pixels[row + left as usize..row + (left + scale).min(rect.w) as usize]
                                .fill(color);
                        }
                    }
                }
            }
        }
    }

    pixels
}
