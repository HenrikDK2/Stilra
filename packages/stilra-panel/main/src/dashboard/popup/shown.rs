//! The last frame of live previews, which often change one card in many.

use stilra_wlclient::{Size, SurfaceDamage};

#[derive(Default)]
pub struct Shown {
    /// Newer pictures arrived. On their own they wait for the popup's next frame, so
    /// several live windows share one repaint per refresh.
    pub outdated: bool,
    size: Size,
    pixels: Vec<u32>,
}

impl Shown {
    /// The damage of presenting `pixels`. With `previews` that is what differs from the
    /// kept frame; the new one is then kept and the old one's memory left in `pixels`.
    pub(super) fn damage(
        &mut self,
        previews: bool,
        size: Size,
        pixels: &mut Vec<u32>,
    ) -> SurfaceDamage {
        self.outdated = false;

        if !previews {
            return SurfaceDamage::Full;
        }

        let damage = if self.size == size {
            changed(&self.pixels, pixels, size.width as usize)
        } else {
            SurfaceDamage::Full
        };

        self.size = size;
        std::mem::swap(&mut self.pixels, pixels);
        damage
    }
}

/// The box around every pixel that differs between two frames of `width` columns.
fn changed(before: &[u32], after: &[u32], width: usize) -> SurfaceDamage {
    let mut rows = before
        .chunks_exact(width)
        .zip(after.chunks_exact(width))
        .enumerate()
        .filter(|(_, (old, new))| old != new)
        .map(|(y, (old, new))| {
            let differs = |(old, new)| old != new;
            let left = old.iter().zip(new).position(differs).unwrap_or(0);
            let right = old.iter().zip(new).rposition(differs).unwrap_or(0);
            (y, left, right)
        });

    let Some((top, mut left, mut right)) = rows.next() else {
        return SurfaceDamage::None;
    };
    let mut bottom = top;

    for (y, first, last) in rows {
        bottom = y;
        left = left.min(first);
        right = right.max(last);
    }

    SurfaceDamage::Buffer {
        x: left as i32,
        y: top as i32,
        width: (right - left + 1) as i32,
        height: (bottom - top + 1) as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size::new(8, 5);

    fn frame(marks: &[(usize, usize)]) -> Vec<u32> {
        let mut pixels = vec![7; 40];
        for (x, y) in marks {
            pixels[y * 8 + x] = 9;
        }
        pixels
    }

    fn edges(damage: SurfaceDamage) -> Option<[i32; 4]> {
        match damage {
            SurfaceDamage::Full => Some([0, 0, 8, 5]),
            SurfaceDamage::None => None,
            SurfaceDamage::Buffer {
                x,
                y,
                width,
                height,
            } => Some([x, y, width, height]),
        }
    }

    #[test]
    fn damage_covers_exactly_the_changed_pixels() {
        let mut shown = Shown::default();
        let mut step = |marks: &[(usize, usize)]| {
            let mut pixels = frame(marks);
            edges(shown.damage(true, SIZE, &mut pixels))
        };

        assert_eq!(step(&[]), Some([0, 0, 8, 5]), "first frame");
        assert_eq!(step(&[]), None);
        assert_eq!(step(&[(2, 1), (6, 3)]), Some([2, 1, 5, 3]));
        assert_eq!(step(&[(2, 1)]), Some([6, 3, 1, 1]), "a pixel turns back");
        assert_eq!(step(&[(0, 0), (2, 1), (7, 4)]), Some([0, 0, 8, 5]));
    }

    #[test]
    fn a_new_size_is_damaged_whole() {
        let mut shown = Shown::default();
        shown.damage(true, SIZE, &mut frame(&[]));
        let turned = Size::new(5, 8);
        assert!(matches!(
            shown.damage(true, turned, &mut frame(&[])),
            SurfaceDamage::Full
        ));
    }
}
