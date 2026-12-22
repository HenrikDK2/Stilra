//! What changed between two frames.

use stilra_ui::Rect;
use stilra_wlclient::SurfaceDamage;

use super::Size;

/// The bounding box of all changed pixels.
pub(crate) fn between(previous: &[u32], next: &[u32], size: Size) -> SurfaceDamage {
    if previous.len() != next.len() {
        return SurfaceDamage::Full;
    }

    let rows = previous
        .chunks_exact(size.width as usize)
        .zip(next.chunks_exact(size.width as usize));
    let mut dirty = Rect::default();

    for (y, (before, after)) in rows.enumerate() {
        dirty = dirty.union(changed(before, after, (0, y as i32)));
    }

    buffer(dirty)
}

/// The changed span of one row that starts at `(x, y)`.
pub(super) fn changed(before: &[u32], after: &[u32], (x, y): (i32, i32)) -> Rect {
    if before == after {
        return Rect::default();
    }

    let mut changed = before.iter().zip(after);
    let first = changed
        .clone()
        .position(|(a, b)| a != b)
        .expect("different row");
    let last = changed.rposition(|(a, b)| a != b).expect("different row");

    Rect::new(x + first as i32, y, (last - first + 1) as i32, 1)
}

pub(super) fn buffer(dirty: Rect) -> SurfaceDamage {
    if dirty.is_empty() {
        SurfaceDamage::None
    } else {
        SurfaceDamage::Buffer {
            x: dirty.x,
            y: dirty.y,
            width: dirty.width,
            height: dirty.height,
        }
    }
}
