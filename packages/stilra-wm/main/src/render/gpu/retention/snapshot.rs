//! Compact one hidden image without submitting GPU work or blocking the SHM queue.
use super::{Retention, State, keep_texture};
use crate::commit::lazy_leave::LazyLeaveSurfaceOps as _;
use crate::commit::scaled::downscale::ScaledDownscaleStateOps as _;
use crate::commit::scaled::gpu::ScaledGpuSurfaceOps as _;
use crate::profile::storage;
use crate::scale::{
    resample::{Source, resample},
    surface::Placement,
};
use crate::state::PixelStorage;
use std::{
    io,
    os::fd::AsFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use stilra_sys_dmabuf::pool::Background;

struct Snapshot {
    id: u32,
    generation: (u64, u64),
    placement: Placement,
    pixels: PixelStorage,
}

/// A dedicated queue with at most one lease. Cancellation precedes the
/// worker join on renderer loss, even if the source remains mapped.
#[derive(Default)]
pub(super) struct Snapshots {
    cancel: Option<Arc<AtomicBool>>,
    worker: Option<Background<Option<Snapshot>>>,
    done: Vec<Option<Snapshot>>,
}

impl Snapshots {
    pub(super) fn busy(&self) -> bool {
        self.cancel.is_some()
    }

    pub(super) fn cancel(&self) {
        if let Some(flag) = &self.cancel {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for Snapshots {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Retention {
    pub(in crate::render::gpu) fn start_snapshot(
        &mut self,
        state: &State,
        index: usize,
    ) -> io::Result<()> {
        let surface = &state.surfaces[index];
        let (Some(image), Some(placement)) =
            (surface.native_scaled_image(), surface.scaling.placement)
        else {
            return Ok(());
        };
        let queue = &mut self.snapshots;
        if queue.busy() {
            return Ok(());
        }
        if queue.worker.is_none() {
            let worker = Background::new("hidden-scale")?;
            state
                .sync
                .poll
                .watch(worker.as_fd(), crate::gpu::HIDDEN_SNAPSHOT)?;
            queue.worker = Some(worker);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        queue.cancel = Some(cancel.clone());
        let id = surface.id;
        let generation = (surface.map_generation, surface.commit_generation);
        let lease = image.pixels.lend();
        let opaque = !surface.image.alpha;
        queue.worker.as_ref().unwrap().spawn(move || {
            let (width, height) = placement.physical;
            let source = Source {
                pixels: lease.bytes(),
                width: placement.crop.2,
                height: placement.crop.3,
                ten_bit: false,
            };
            let mut pixels = PixelStorage::new(width as usize * height as usize * 4);
            // Mutable access revokes the lease. Yield the source promptly on
            // replacement, reveal, unmap or renderer shutdown.
            // Eight rows also enable the tiled bilinear kernel.
            for y in (0..height).step_by(8) {
                if lease.revoked() || cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let rows = 8.min(height - y);
                resample(&source, &placement, &mut pixels, (0, y, width, rows));
                // Render targets sample alpha directly. An XRGB client may
                // put anything in the otherwise unused high byte.
                if opaque {
                    let stride = width as usize * 4;
                    for pixel in pixels[y as usize * stride..(y + rows) as usize * stride]
                        .as_chunks_mut::<4>()
                        .0
                    {
                        pixel[3] = 255;
                    }
                }
            }
            Some(Snapshot {
                id,
                generation,
                placement,
                pixels,
            })
        });
        Ok(())
    }

    pub(super) fn finished_snapshot(&mut self, state: &State) -> Option<(usize, PixelStorage)> {
        let queue = &mut self.snapshots;
        if !queue.busy() {
            return None;
        }
        queue.worker.as_ref()?.finished(&mut queue.done);
        let done = queue.done.pop()?;
        let cancelled = queue.cancel.take()?.load(Ordering::Relaxed);
        let done = done?;
        let index = state.surfaces.iter().position(|s| s.id == done.id)?;
        let surface = &state.surfaces[index];
        if cancelled
            || self.parked != Some(done.id)
            || (surface.map_generation, surface.commit_generation) != done.generation
            || surface.scaling.placement != Some(done.placement)
            || keep_texture(state, surface)
            || !state.can_park_downscaled(surface, stilra_sys::time::monotonic_ns())
        {
            return None;
        }
        Some((index, done.pixels))
    }
}

/// `State` operations of this module.
pub(crate) trait RetentionSnapshotStateOps {
    /// Completion changes only hidden storage, never damage or frame scheduling.
    fn collect_hidden_snapshot(&mut self);
}

impl RetentionSnapshotStateOps for State {
    fn collect_hidden_snapshot(&mut self) {
        let Some(mut gpu) = self.render.gpu.take() else {
            return;
        };
        if let Some((index, pixels)) = gpu.retention.finished_snapshot(self)
            && !gpu.shm_holds.holds(self.surfaces[index].id)
            && !gpu.core.canvas.commit_pending(self.surfaces[index].id)
        {
            let surface = &mut self.surfaces[index];
            gpu.core.damage.remove(&surface.id);
            surface.install_downscale_snapshot(pixels);
            storage::backing(surface, storage::Change::Scale);
        }
        self.render.gpu = Some(gpu);
    }
}
