mod font;
use wm_core::layout::Rect;
pub struct Banner {
    pub rect: Rect,
    pixels: Vec<u8>,
}
impl Banner {
    pub fn new(w: i32, h: i32, errors: &[String]) -> Self {
        let scale = if w > 2560 { 2 } else { 1 };
        let cols = ((w / scale - 8) / 6).clamp(1, 110) as usize;
        let capacity = ((h / scale - 8) / 10).max(1) as usize;
        let mut rows = Vec::new();
        let mut shown = 0;
        for error in errors.iter().take(8) {
            let mut lines = error.lines();
            let header = lines.next().unwrap_or_default();
            // The path is useful on stderr; lead with the line number on screen.
            let header = header.rsplit_once('/').map_or(header, |(_, name)| name);
            let source = lines.next();
            let underline = lines.next().unwrap_or_default();
            let mut group = vec![(header, 0..0)];
            if let Some(source) = source {
                let start = underline.find('^').unwrap_or(0);
                group.push((source, start..underline.len()));
            }
            group.extend(lines.map(|l| (l, 0..0)));
            if rows.len() + group.len() + usize::from(shown + 1 < errors.len()) > capacity
                && shown > 0
            {
                break;
            }
            rows.extend(group);
            shown += 1;
        }
        let more = format!("+{} more", errors.len() - shown);
        if shown < errors.len() {
            rows.truncate(capacity.saturating_sub(1));
            rows.push((&more, 0..0))
        }
        let width = (rows
            .iter()
            .map(|(s, _)| s.chars().count())
            .max()
            .unwrap_or(0)
            .min(cols) as i32
            * 6
            + 8)
            * scale;
        let rect = Rect::new(
            0,
            0,
            width.min(w),
            ((rows.len() as i32 * 10 + 8) * scale).min(h),
        );
        let mut pixels = [40, 33, 30, 255].repeat((rect.w * rect.h) as usize);
        for (row, (text, accent)) in rows.into_iter().enumerate() {
            let truncated = text.chars().nth(cols).is_some();
            for (col, ch) in text.chars().take(cols).enumerate() {
                let ch = if truncated && col + 3 >= cols {
                    '.'
                } else if ch.is_ascii_graphic() || ch == ' ' {
                    ch
                } else {
                    '?'
                };
                let color = if accent.contains(&col) {
                    [90, 191, 255, 255]
                } else {
                    [231, 237, 240, 255]
                };
                for (y, bits) in font::GLYPHS[ch as usize - 32].iter().enumerate() {
                    for x in 0..5 {
                        if bits & (16 >> x) == 0 {
                            continue;
                        }
                        let left = (4 + (col * 6 + x) as i32) * scale;
                        let top = (4 + (row * 10 + y) as i32) * scale;
                        for py in top..(top + scale).min(rect.h) {
                            for px in left..(left + scale).min(rect.w) {
                                let i = ((py * rect.w + px) * 4) as usize;
                                pixels[i..i + 4].copy_from_slice(&color);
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
            let src = ((y * self.rect.w + r.x) * 4) as usize;
            let dst = ((y * w + r.x) * 4) as usize;
            let len = r.w as usize * 4;
            if len > 0 {
                frame[dst..dst + len].copy_from_slice(&self.pixels[src..src + len])
            }
        }
    }
}
