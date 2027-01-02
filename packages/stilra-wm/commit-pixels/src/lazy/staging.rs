//! Which rects of a texture-only commit get staged, and the inline copy of their rows.
use super::{COMMIT_LIMIT, Damage, Rect};
use wm_buffer::shm::{
    Buffer,
    copies::{Prepared, clipped_rects},
};
use wm_commit_intake::lazy_renderer::GpuLazyRenderer;

/// Take the prepared vector when possible. Only an exact match within the
/// staging limit lets the commit use the worker's rows or hashes.
pub fn take_damage(
    current: &Damage,
    bounds: Rect,
    waiting: usize,
    prepared: Option<&mut Prepared<stilra_sys_vulkan_canvas::Canvas>>,
    mut spare: Vec<Rect>,
) -> (Vec<Rect>, bool) {
    let clipped = || clipped_rects(current.iter(), bounds);
    let Some(Prepared::Copied { damage, .. } | Prepared::Hashed { damage, .. }) = prepared else {
        spare.clear();
        spare.extend(clipped());
        return (spare, false);
    };

    let mut damage = std::mem::take(damage);
    if waiting + damage.len() <= COMMIT_LIMIT && clipped().eq(damage.iter().copied()) {
        return (damage, true);
    }

    damage.clear();
    damage.extend(clipped());
    (damage, false)
}

/// Stage every inline rectangle through the operation's one lazily selected view.
pub fn copy_inline_damage<'a>(
    gpu: &mut wm_state::GpuRenderer,
    id: u32,
    buffer: &Buffer,
    damages: &[Rect],
    mut read: impl FnMut() -> Option<&'a stilra_sys::memory::Mapping>,
) -> bool {
    for &damage in damages {
        let Ok(rows) = gpu.commit_rows(id, damage) else {
            return false;
        };

        let row = damage.w as usize * 4;
        let source = buffer.offset + damage.y as usize * buffer.stride + damage.x as usize * 4;
        let Some(map) = read() else { return false };
        if !wm_buffer::shm::packed::copy_mapping(
            map,
            &buffer.file,
            source,
            buffer.stride,
            row,
            rows,
        ) {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests;
