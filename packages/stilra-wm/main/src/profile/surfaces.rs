use crate::state::Surface;

use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use wayland_server::Resource;
use wm_buffer::{SolidPixel, dmabuf::Image, shm::Buffer};
use wm_core::layout::Rect;

pub(crate) use wm_profile_probe::surfaces::{
    lazy_gate, oversized, owner_start_ticks, resample, upload, upload_rects, upload_routes,
    viewport_fallback,
};

pub(crate) fn received(surface: &mut Surface, receipt: u64, cached: bool) {
    if surface.trace.received_ns != 0 && cached {
        stilra_trace::profile::instant!(
            "surface-superseded",
            [surface.id.into(), surface.trace.received_ns, receipt, 0]
        );
    }

    surface.trace.received_ns = receipt;
    xwayland_identity(surface);
}

#[inline]
pub(crate) fn cached(surface: &Surface) {
    stilra_trace::profile::instant!(
        "surface-queued",
        [surface.id.into(), surface.trace.received_ns, 0, 0]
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
            .staged
            .buffer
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
                    .get_data::<wm_capture::policy::Origin>()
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
    wm_profile_probe::surfaces::xwayland_identity(
        surface.id,
        surface.x.window,
        surface.x.pid,
        surface.x.owner,
    );
}

pub(crate) fn applied(surface: &mut Surface) {
    surface.commit_generation = surface.commit_generation.wrapping_add(1);
    let received_ns = std::mem::take(&mut surface.trace.received_ns);
    stilra_trace::profile::instant!(
        "surface-applied",
        [surface.id.into(), surface.commit_generation, received_ns, 0]
    );

    if surface.staged.buffer.as_set().is_some() {
        stilra_trace::profile::phase_tagged("surface-applied", client_pid(surface));
    }
}

/// The first frame callback sent to a client, for `just bench-stress --startup`.
pub(crate) fn callback_sent(surface: &Surface) {
    stilra_trace::profile::phase_tagged("frame-callback", client_pid(surface));
}

fn client_pid(surface: &Surface) -> u64 {
    surface
        .obj
        .client()
        .and_then(|client| {
            client
                .get_data::<wm_capture::policy::Origin>()
                .and_then(|origin| origin.pid)
        })
        .map_or(0, u64::from)
}

pub(crate) fn attachment(surface: &Surface) {
    if !stilra_trace::profile::enabled() {
        return;
    }

    let Some(buffer) = surface.staged.buffer.as_set() else {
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
        | (u64::from(surface.hints.color.is_some()) << 2);

    stilra_trace::profile::instant!(
        "surface-buffer",
        [
            id,
            kind | (u64::from(u32::from_le_bytes(format)) << 32),
            modifier,
            (u64::from(width as u32) << 32) | u64::from(height as u32),
        ]
    );

    if let Some((before, rect)) = surface.trace.viewport_damage {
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

/// Profile surfaces behaviour of the compositor.
pub(crate) trait ProfileSurfacesState {
    /// Sets the window drag; its `window-grab` span (arg0 window, arg1 0 move/1 resize,
    /// arg2 surface) stays open until `take_drag`.
    fn set_drag(&mut self, drag: crate::drag::Drag);
    /// Ends the window drag and its `window-grab` span.
    fn take_drag(&mut self) -> Option<crate::drag::Drag>;
    /// `focus-change` instant: arg0 previous surface, arg1 new surface, arg2 cause
    /// (0 keyboard held, 1 pointer button held, 2 other). Ids are 0 for no surface.
    fn profile_focus_change(&self, next: Option<u32>);
}

impl ProfileSurfacesState for crate::state::State {
    fn set_drag(&mut self, drag: crate::drag::Drag) {
        let id = u64::from(drag.id);
        self.diagnostics.capture.grab =
            stilra_trace::profile::span!("window-grab", [id, u64::from(drag.resize), id, 0]);
        self.drag = Some(drag);
    }

    #[inline]
    fn take_drag(&mut self) -> Option<crate::drag::Drag> {
        self.diagnostics.capture.grab = None;
        self.drag.take()
    }

    fn profile_focus_change(&self, next: Option<u32>) {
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
