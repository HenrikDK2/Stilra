//! Release points of explicit sync commits, signaled once wm stops using the buffer.
use super::Point;
use crate::handlers::linux_dmabuf::Image;
use crate::state::State;

use std::collections::HashMap;
use std::os::fd::AsFd;
use std::sync::Arc;

use stilra_sys_display::drm::syncobj::Timeline;
use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, sync_file_ready};
use wayland_server::{Resource, backend::ClientId, protocol::wl_buffer::WlBuffer};

/// Most pending explicit-sync release points one client may hold at once.
pub(super) const MAX_RELEASE_POINTS_PER_CLIENT: usize = 256;

/// Most imported DRM syncobj timeline handles one client may hold at once.
pub(super) const MAX_TIMELINES_PER_CLIENT: usize = 256;

/// Release points whose buffer wm may still read, plus per-client timeline counts.
#[derive(Default)]
pub(crate) struct Releases {
    points: Vec<(WlBuffer, Point)>,
    timelines: HashMap<ClientId, usize>,
}

impl Releases {
    pub(super) fn count_for_client(&self, buffer: &WlBuffer) -> usize {
        self.points
            .iter()
            .filter(|(known, _)| known.id().same_client_as(&buffer.id()))
            .count()
    }

    pub(super) fn contains(&self, point: &Point) -> bool {
        self.points.iter().any(|(_, known)| {
            Arc::ptr_eq(&known.timeline, &point.timeline) && known.value == point.value
        })
    }

    pub(crate) fn has_buffer(&self, buffer: &WlBuffer) -> bool {
        self.points.iter().any(|(known, _)| known == buffer)
    }

    pub(super) fn add(&mut self, buffer: &WlBuffer, point: Point) {
        self.points.push((buffer.clone(), point));
    }

    /// Signals a point whose commit never used its buffer and removes it from pending points.
    pub(super) fn signal_now(&mut self, point: Option<Point>) {
        if let Some(point) = point {
            if let Some(index) = self.points.iter().rposition(|(_, known)| {
                Arc::ptr_eq(&known.timeline, &point.timeline) && known.value == point.value
            }) {
                self.points.swap_remove(index);
            }

            signal(None, &point);
        }
    }

    /// Reserves one timeline slot for `client`, returning `false` at the cap.
    pub(super) fn try_reserve_timeline(&mut self, client: &ClientId) -> bool {
        let count = self.timelines.get(client).copied().unwrap_or(0);
        if count >= MAX_TIMELINES_PER_CLIENT {
            return false;
        }

        self.timelines.insert(client.clone(), count + 1);
        true
    }

    /// Releases one timeline slot for `client`, removing the map entry at zero.
    pub(super) fn release_timeline(&mut self, client: &ClientId) {
        if let Some(count) = self.timelines.get_mut(client) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.timelines.remove(client);
            }
        }
    }

    /// Reserves a per-client timeline slot before importing and rolls it back on failure.
    pub(super) fn import_timeline_with(
        &mut self,
        client: &ClientId,
        import: impl FnOnce() -> std::io::Result<Timeline>,
    ) -> Result<Arc<Timeline>, &'static str> {
        if !self.try_reserve_timeline(client) {
            return Err("too many syncobj timelines");
        }

        match import() {
            Ok(timeline) => Ok(Arc::new(timeline)),
            Err(_) => {
                self.release_timeline(client);
                Err("cannot import the syncobj timeline")
            }
        }
    }
}

impl State {
    /// Signals the release point of every buffer that is no longer shown, queued,
    /// cached by a subsurface, read by a copy or waiting for a frame to retire it.
    /// Runs where wl_buffer.release is sent (`State::finish_dma_release`).
    pub(crate) fn signal_release_points(&mut self) {
        if self.dma_release.syncobj.points.is_empty() {
            return;
        }

        let mut surface_holds =
            crate::handlers::linux_dmabuf::held::SurfaceHolds::new(&self.surfaces);

        self.dma_release.signal_points(&mut surface_holds);
    }
}

impl crate::handlers::linux_dmabuf::Release {
    /// Signals the points of buffers neither this release state nor `surface_holds` holds.
    pub(crate) fn signal_points(
        &mut self,
        surface_holds: &mut impl crate::handlers::linux_dmabuf::held::Held,
    ) {
        if self.syncobj.points.is_empty() {
            return;
        }

        let mut points = std::mem::take(&mut self.syncobj.points);

        points.retain(|(buffer, point)| {
            let held = self.holds(buffer) || surface_holds.holds(buffer);

            if !held {
                signal(Some(buffer), point);
            }

            held
        });

        self.syncobj.points = points;
    }
}

/// Signals `point` once outstanding reads of `buffer` (implicit read fences, like a
/// Vulkan frame's) finish; from the CPU when none are pending.
fn signal(buffer: Option<&WlBuffer>, point: &Point) {
    let fence = buffer
        .and_then(|buffer| buffer.data::<Image>())
        .and_then(|image| export_sync_file(image.fd.as_fd(), Access::Write).ok())
        .filter(|fence| !sync_file_ready(fence.as_fd()).unwrap_or(true));

    // Best effort: a refused signal leaves the client waiting, as a lost release would.
    let _ = match fence {
        Some(fence) => point.timeline.signal_with(point.value, fence.as_fd()),
        None => point.timeline.signal(point.value),
    };
}

#[cfg(feature = "unit-tests")]
#[path = "linux_drm_syncobj_bounds_tests.rs"]
pub(super) mod bounds_tests;
#[cfg(feature = "unit-tests")]
#[path = "linux_drm_syncobj_release_tests.rs"]
mod tests;
