//! Every SHM slot accumulates the damage since it was last written.
use stilra_ui::Rect;
use stilra_wlclient::{Size, SurfaceDamage};

fn region(damage: SurfaceDamage, size: Size) -> Rect {
    let bounds = super::extent(size);
    match damage {
        SurfaceDamage::Full => bounds,
        SurfaceDamage::None => Rect::default(),
        SurfaceDamage::Buffer {
            x,
            y,
            width,
            height,
        } => bounds.intersection(Rect::new(x, y, width, height)),
    }
}

pub(super) fn merge(history: &mut SurfaceDamage, damage: SurfaceDamage, size: Size) {
    if matches!(history, SurfaceDamage::Full) || matches!(damage, SurfaceDamage::Full) {
        *history = SurfaceDamage::Full;
    } else {
        let Rect {
            x,
            y,
            width,
            height,
        } = region(*history, size).union(region(damage, size));
        *history = SurfaceDamage::Buffer {
            x,
            y,
            width,
            height,
        };
    }
}

pub(super) fn copy(
    size: Size,
    history: &mut SurfaceDamage,
    pixels: &[u32],
    mut write: impl FnMut(usize, &[u32]),
) {
    let rect = region(std::mem::replace(history, SurfaceDamage::None), size);
    if rect.is_empty() {
        return;
    }
    let stride = size.width as usize;
    if rect.width as usize == stride {
        let at = rect.y as usize * stride;
        write(at, &pixels[at..at + stride * rect.height as usize]);
    } else {
        for y in rect.y..rect.bottom() {
            let at = y as usize * stride + rect.x as usize;
            write(at, &pixels[at..at + rect.width as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_slots_copy_everything_then_accumulate_only_changed_rows() {
        let size = Size::new(20, 10);
        let pixels = vec![5; 200];
        let mut history = SurfaceDamage::default();
        let mut written = Vec::new();
        let mut write = |at: usize, row: &[u32]| written.push((at, row.len()));
        copy(size, &mut history, &pixels, &mut write);
        copy(size, &mut history, &pixels, &mut write);
        for x in [2, 4] {
            merge(
                &mut history,
                SurfaceDamage::Buffer {
                    x,
                    y: 8,
                    width: 1,
                    height: 5,
                },
                size,
            );
        }
        copy(size, &mut history, &pixels, &mut write);
        assert_eq!(written, [(0, 200), (162, 3), (182, 3)]);
    }

    #[test]
    fn warm_4k_caret_damage_is_small() {
        let mut history = SurfaceDamage::None;
        let size = Size::new(3840, 2160);
        merge(
            &mut history,
            SurfaceDamage::Buffer {
                x: 2,
                y: 4,
                width: 2,
                height: 20,
            },
            size,
        );
        let mut copied = 0;
        copy(size, &mut history, &vec![0; size.area()], |_, row| {
            copied += row.len()
        });
        assert_eq!(copied, 40);
    }
}
