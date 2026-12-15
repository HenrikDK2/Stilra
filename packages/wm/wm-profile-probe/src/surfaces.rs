//! Surface probes: commit, upload and viewport evidence keyed by surface id.
use wm_core::layout::Rect;

pub fn owner_start_ticks(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Field 2 can contain spaces and closing parentheses. Count from field 3.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

/// Identity of an Xwayland surface: arg1 X window, arg2 client pid, arg3 owner window.
pub fn xwayland_identity(surface: u32, window: Option<u32>, pid: u32, owner: u32) {
    stilra_trace::profile::observe(false, || {
        let xid = window?;
        Some((
            "surface-xwayland",
            [surface.into(), xid.into(), pid.into(), owner.into()],
        ))
    });
}

/// WM-16: an image beyond the largest texture is neither uploaded nor drawn. Traced once per
/// size: arg1 width, arg2 height, arg3 the texture edge limit.
pub fn oversized(surface: u32, width: i32, height: i32) {
    stilra_trace::profile::instant!(
        "surface-oversized",
        [
            surface.into(),
            width.max(0) as u64,
            height.max(0) as u64,
            stilra_sys_vulkan::vk::MAX_TEXTURE_EDGE as u64,
        ]
    );
}

/// Viewport damage fell back to the whole buffer: arg1 reason (1 geometry changed this commit,
/// 2 buffer size unknown, 3 `viewport_damage` rejected the geometry: buffer not a multiple of
/// its scale, fractional source without destination, or empty extent), arg2 damage pixels.
pub fn viewport_fallback(surface: u32, reason: u64, before: u64) {
    stilra_trace::profile::instant!(
        "surface-viewport-fallback",
        [surface.into(), reason, before, 0]
    );
}

/// Traced when the reasons a surface is not textured-only change.
pub fn lazy_gate(surface: u32, mask: u32) {
    stilra_trace::profile::instant!("surface-lazy-gate", [surface.into(), mask.into(), 0, 0]);
}

pub fn resample(surface: u32) -> Option<stilra_trace::profile::Span> {
    stilra_trace::profile::span!("surface-resample", [surface.into(), 0, 0, 0])
}

/// Per-surface upload evidence on an upload span: arg1 bytes, arg2 rect count, arg3 staging
/// pool hits (high 32 bits) and misses (low 32 bits); both stay 0 off the staging pool.
pub fn upload_stats(
    span: Option<&mut stilra_trace::profile::Span>,
    bytes: u64,
    rects: u64,
    pool_hits: u64,
    pool_misses: u64,
) {
    if let Some(span) = span {
        span.set_arg(1, bytes);
        span.set_arg(2, rects);
        span.set_arg(
            3,
            (pool_hits.min(u32::MAX.into()) << 32) | pool_misses.min(u32::MAX.into()),
        );
    }
}

/// Complete one upload with the ledgers drained for this texture. Commit staging
/// and later frame writes are disjoint, even on a surface with a held buffer.
pub fn upload_routes(
    span: &mut Option<stilra_trace::profile::Span>,
    surface: u32,
    writes: &[stilra_sys_vulkan::vk::CommitStats],
) {
    let Some(span) = span else { return };
    let mut total = stilra_sys_vulkan::vk::CommitStats::default();
    for write in writes {
        total.bytes += write.bytes;
        total.pinned_bytes += write.pinned_bytes;
        total.rects += write.rects;
        total.pool_hits += write.pool_hits;
        total.pool_misses += write.pool_misses;
    }
    upload_stats(
        Some(span),
        total.bytes + total.pinned_bytes,
        total.rects,
        total.pool_hits,
        total.pool_misses,
    );
    stilra_trace::profile::instant!(
        "surface-upload-path",
        [surface.into(), total.bytes, total.pinned_bytes, 0]
    );
}

/// Upload span for CPU-written `rects` of a surface whose whole image is `bounds`.
pub fn upload_rects(
    surface: u32,
    rects: &[Rect],
    bounds: Rect,
) -> Option<stilra_trace::profile::Span> {
    let mut span = upload(surface, rects == [bounds]);
    let bytes = rects
        .iter()
        .map(|rect| u64::from(rect.w.max(0) as u32) * u64::from(rect.h.max(0) as u32) * 4)
        .sum();
    upload_stats(span.as_mut(), bytes, rects.len() as u64, 0, 0);

    span
}

pub fn upload(surface: u32, full: bool) -> Option<stilra_trace::profile::Span> {
    let path = if full {
        "surface-full-upload"
    } else {
        "surface-damage-upload"
    };
    stilra_trace::profile::span!(path, [surface.into(), 0, 0, 0])
}

#[cfg(test)]
mod tests;
