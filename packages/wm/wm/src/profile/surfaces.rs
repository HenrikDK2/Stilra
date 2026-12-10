use crate::{
    handlers::{Buffer, linux_dmabuf::Image, single_pixel_buffer::SolidPixel},
    state::Surface,
};

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use wayland_server::Resource;
use wm_core::layout::Rect;

pub(crate) fn owner_start_ticks(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Field 2 can contain spaces and closing parentheses. Count from field 3.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}

pub(crate) fn received(surface: &mut Surface, receipt: u64, cached: bool) {
    if surface.profile_received_ns != 0 && cached {
        stilra_trace::profile::instant!(
            "surface-superseded",
            [surface.id.into(), surface.profile_received_ns, receipt, 0]
        );
    }

    surface.profile_received_ns = receipt;
    xwayland_identity(surface);
}

#[inline]
pub(crate) fn cached(surface: &Surface) {
    stilra_trace::profile::instant!(
        "surface-queued",
        [surface.id.into(), surface.profile_received_ns, 0, 0]
    );
}

/// Every commit that passes validation, whatever its path (`surface-queued` only covers fenced or
/// timing-held ones): arg0 surface, arg1 client pid, arg2 flags (bits 0-1 buffer kind
/// 0 none/1 shm/2 dmabuf/3 solid, bit 2 explicit acquire point, bit 3 subsurface, bit 4
/// synchronized, bit 5 held in a synchronized subsurface cache), arg3 commit generation.
pub(crate) fn committed(surface: &Surface, held: bool) {
    stilra_trace::profile::instant!("surface-commit", {
        // A subsurface commit has already moved its buffer into the sync cache.
        let attached = surface
            .pending
            .as_set()
            .or_else(|| surface.sub.as_ref().and_then(|sub| sub.cached_buffer()));
        let kind = attached.map_or(0, |buffer| {
            if buffer.data::<Image>().is_some() {
                2
            } else if buffer.data::<Buffer>().is_some() {
                1
            } else if buffer.data::<SolidPixel>().is_some() {
                3
            } else {
                0
            }
        });
        let pid = surface
            .obj
            .client()
            .and_then(|client| {
                client
                    .get_data::<crate::capture::policy::Origin>()
                    .and_then(|origin| origin.pid)
            })
            .map_or(0, u64::from);
        let sub = surface.sub.as_ref();
        let flags = kind
            | u64::from(surface.sync.as_ref().is_some_and(|sync| {
                sync.pending.acquire.is_some() || sync.cached.acquire.is_some()
            })) << 2
            | u64::from(sub.is_some()) << 3
            | u64::from(sub.is_some_and(|sub| sub.sync)) << 4
            | u64::from(held) << 5;

        [surface.id.into(), pid, flags, surface.commit_generation]
    });
}

pub(crate) fn xwayland_identity(surface: &Surface) {
    stilra_trace::profile::observe(false, || {
        let xid = surface.x.window?;
        Some((
            "surface-xwayland",
            [
                surface.id.into(),
                xid.into(),
                surface.x.pid.into(),
                surface.x.owner.into(),
            ],
        ))
    });
}

pub(crate) fn applied(surface: &mut Surface) {
    surface.commit_generation = surface.commit_generation.wrapping_add(1);
    let received_ns = std::mem::take(&mut surface.profile_received_ns);
    stilra_trace::profile::instant!(
        "surface-applied",
        [surface.id.into(), surface.commit_generation, received_ns, 0]
    );
}

pub(crate) fn attachment(surface: &Surface) {
    if !stilra_trace::profile::enabled() {
        return;
    }

    let Some(buffer) = surface.pending.as_set() else {
        return;
    };

    let (kind, format, modifier, width, height) = if let Some(image) = buffer.data::<Image>() {
        (2, image.format, image.modifier, image.width, image.height)
    } else if let Some(image) = buffer.data::<Buffer>() {
        let format = match (image.alpha, image.ten_bit) {
            (false, false) => *b"XR24",
            (true, false) => *b"AR24",
            (false, true) => *b"XR30",
            (true, true) => *b"AR30",
        };

        (1, format, 0, image.w, image.h)
    } else if buffer.data::<SolidPixel>().is_some() {
        (3, *b"RGBA", 0, 1, 1)
    } else {
        return;
    };

    let id = u64::from(surface.id);

    if let Some(client) = surface.obj.client() {
        let client_id = BuildHasherDefault::<DefaultHasher>::new().hash_one(client.id());
        stilra_trace::profile::instant!("surface-client", [id, client_id, 0, 0]);
    }

    let extent = Rect::new(0, 0, width, height);
    let area = u64::from(width as u32) * u64::from(height as u32);
    let damaged: u64 = surface
        .damage
        .iter()
        .map(|rect| rect.clip(extent))
        .map(|rect| u64::from(rect.w as u32) * u64::from(rect.h as u32))
        .sum();
    let geometry = &surface.scaling.current;
    let flags = u64::from(geometry.source.is_some())
        | (u64::from(geometry.destination.is_some()) << 1)
        | (u64::from(surface.color.is_some()) << 2);

    stilra_trace::profile::instant!(
        "surface-buffer",
        [
            id,
            kind | (u64::from(u32::from_le_bytes(format)) << 32),
            modifier,
            (u64::from(width as u32) << 32) | u64::from(height as u32),
        ]
    );

    if let Some((before, rect)) = surface.profile_viewport_damage {
        // Next to the ratio in `surface-buffer-geometry`: the same damage after the viewport,
        // scale and transform mapping, as the buffer rect that will be uploaded.
        let pack = |high: i32, low: i32| (u64::from(high as u32) << 32) | u64::from(low as u32);
        stilra_trace::profile::instant!(
            "surface-buffer-viewport",
            [id, before, pack(rect.x, rect.y), pack(rect.w, rect.h)]
        );
    }

    stilra_trace::profile::instant!(
        "surface-buffer-geometry",
        [
            id,
            u64::from(geometry.buffer_scale as u32) << 32 | u64::from(surface.scale.units_120()),
            damaged.min(area),
            flags,
        ]
    );
}

/// WM-16: an image beyond the largest texture is neither uploaded nor drawn. Traced once per
/// size: arg1 width, arg2 height, arg3 the texture edge limit.
pub(crate) fn oversized(surface: u32, width: i32, height: i32) {
    stilra_trace::profile::instant!(
        "surface-oversized",
        [
            surface.into(),
            width.max(0) as u64,
            height.max(0) as u64,
            stilra_sys::vk::MAX_TEXTURE_EDGE as u64,
        ]
    );
}

/// Viewport damage fell back to the whole buffer: arg1 reason (1 geometry changed this commit,
/// 2 buffer size unknown, 3 `viewport_damage` rejected the geometry: buffer not a multiple of
/// its scale, fractional source without destination, or empty extent), arg2 damage pixels.
pub(crate) fn viewport_fallback(surface: u32, reason: u64, before: u64) {
    stilra_trace::profile::instant!(
        "surface-viewport-fallback",
        [surface.into(), reason, before, 0]
    );
}

/// Traced when the reasons a surface is not textured-only change.
pub(crate) fn lazy_gate(surface: u32, mask: u32) {
    stilra_trace::profile::instant!("surface-lazy-gate", [surface.into(), mask.into(), 0, 0]);
}

pub(crate) fn resample(surface: u32) -> Option<stilra_trace::profile::Span> {
    stilra_trace::profile::span!("surface-resample", [surface.into(), 0, 0, 0])
}

/// Per-surface upload evidence on an upload span: arg1 bytes, arg2 rect count, arg3 staging
/// pool hits (high 32 bits) and misses (low 32 bits); both stay 0 off the staging pool.
pub(crate) fn upload_stats(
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

/// Close a composition-time CPU upload: the staging pool outcome goes on the span (arg3) and
/// `surface-upload-path` splits the bytes by route (arg1 staged through the frame pool, arg2
/// copied on the GPU from pinned client pages).
pub(crate) fn upload_routes(
    span: &mut Option<stilra_trace::profile::Span>,
    uploads: &mut stilra_sys::vk::Uploads<'_>,
    surface: u32,
) {
    let stats = uploads.write_stats_take(surface);

    if let Some(span) = span {
        span.set_arg(
            3,
            (stats.pool_hits.min(u32::MAX.into()) << 32) | stats.pool_misses.min(u32::MAX.into()),
        );
    }

    stilra_trace::profile::instant!(
        "surface-upload-path",
        [surface.into(), stats.bytes, stats.pinned_bytes, 0]
    );
}

/// Upload span for CPU-written `rects` of a surface whose whole image is `bounds`.
pub(crate) fn upload_rects(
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

pub(crate) fn upload(surface: u32, full: bool) -> Option<stilra_trace::profile::Span> {
    let path = if full {
        "surface-full-upload"
    } else {
        "surface-damage-upload"
    };
    stilra_trace::profile::span!(path, [surface.into(), 0, 0, 0])
}

impl crate::state::State {
    /// Sets the window drag; its `window-grab` span (arg0 window, arg1 0 move/1 resize,
    /// arg2 surface) stays open until `take_drag`.
    pub(crate) fn set_drag(&mut self, drag: crate::drag::Drag) {
        let id = u64::from(drag.id);
        self.profile_capture.grab =
            stilra_trace::profile::span!("window-grab", [id, u64::from(drag.resize), id, 0]);
        self.drag = Some(drag);
    }

    /// Ends the window drag and its `window-grab` span.
    pub(crate) fn take_drag(&mut self) -> Option<crate::drag::Drag> {
        self.profile_capture.grab = None;
        self.drag.take()
    }

    /// `focus-change` instant: arg0 previous surface, arg1 new surface, arg2 cause
    /// (0 keyboard held, 1 pointer button held, 2 other). Ids are 0 for no surface.
    pub(crate) fn profile_focus_change(&self, next: Option<u32>) {
        stilra_trace::profile::instant!("focus-change", {
            let previous = self
                .focused
                .as_ref()
                .and_then(|obj| self.surfaces.iter().find(|s| s.obj == *obj))
                .map_or(0, |s| u64::from(s.id));
            let cause = if self.seat.pressed_button.is_some() {
                1
            } else if self.seat.pressed.iter().any(|down| *down) {
                0
            } else {
                2
            };

            [previous, u64::from(next.unwrap_or(0)), cause, 0]
        });
    }
}
