//! Release points of explicit sync commits, signaled once wm stops using the buffer.
use super::Point;
use crate::handlers::linux_dmabuf::Image;
use crate::state::State;

use std::os::fd::AsFd;

use stilra_sys_dmabuf::dmabuf::{Access, export_sync_file, sync_file_ready};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Release points whose buffer wm may still read.
#[derive(Default)]
pub(crate) struct Releases {
    points: Vec<(WlBuffer, Point)>,
}

impl Releases {
    pub(super) fn add(&mut self, buffer: &WlBuffer, point: Point) {
        self.points.push((buffer.clone(), point));
    }

    /// Signals a point whose commit never used its buffer.
    pub(super) fn signal_now(&mut self, point: Option<Point>) {
        if let Some(point) = point {
            signal(None, &point);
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
#[path = "linux_drm_syncobj_release_tests.rs"]
mod tests;
