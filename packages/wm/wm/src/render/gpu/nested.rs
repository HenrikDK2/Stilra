//! Nested frames use the host's buffer release and frame callback for pacing.
use super::{Renderer, lost, scene};
use crate::state::State;
use std::io::Result;
use std::os::fd::{AsFd, BorrowedFd};
use stilra_sys::{
    dmabuf,
    vk::{Format, ScanoutImage},
};

impl Renderer {
    pub(crate) fn nested_targets(
        &mut self,
        size: (i32, i32),
        format: Format,
        modifiers: &[u64],
        count: usize,
    ) -> Result<Vec<ScanoutImage>> {
        self.canvas.resize(size.0 as u32, size.1 as u32)?;
        self.canvas.make_scanout(format, Some(modifiers), count)?;
        self.software = true;
        self.caches.clear();
        self.propagation.clear();
        (0..count).map(|index| self.canvas.export(index)).collect()
    }
}

impl State {
    pub(crate) fn nested_software(&mut self) {
        if let Some(mut gpu) = self.gpu.take() {
            if !gpu.software {
                self.dirty.add(self.bounds());
                gpu.caches.clear();
                gpu.propagation.clear();
            }

            gpu.software = true;
            gpu.imports.restore_pixels(self, true);
            self.gpu = Some(gpu);
        }
    }

    pub(crate) fn nested_can_draw(&self) -> bool {
        self.gpu.is_some() && self.presented.is_none() && !scene::software(self)
    }

    pub(crate) fn nested_gpu_draw(&mut self, index: usize, image: BorrowedFd<'_>) -> bool {
        let mut gpu = self.gpu.take().expect("renderer selected");
        gpu.imports.begin_compose(&mut self.trace);

        if gpu.software {
            self.dirty.add(self.bounds());
        }

        gpu.canvas.select(index);
        crate::render::hdr_surface::plan(self);
        gpu.propagation.apply(self, &mut gpu.caches);
        gpu.merge_dirty(self);

        let result = if gpu.imports.lost {
            Err(lost::import_error())
        } else {
            gpu.draw(self).and_then(|(fence, _)| {
                dmabuf::import_sync_file(image, dmabuf::Access::Write, fence.as_fd())?;
                gpu.profile_fence = stilra_trace::profile::span!(
                    "fence",
                    [gpu.profile_frame.unwrap_or(0), 0, 0, 0]
                );
                gpu.capture
                    .watch(fence, &self.dma_poll, gpu.profile_frame.is_some())
            })
        };

        if let Err(error) = result {
            self.gpu_lost(gpu, error, &self.dma_poll.clone());
            return false;
        }

        gpu.software = false;
        self.gpu = Some(gpu);

        true
    }
}
