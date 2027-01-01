//! One attempt to restore unchanged dma-bufs on a replacement renderer/copier.
use super::{Image, State, WlBuffer};
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use wayland_server::Resource;

/// `State` operations of this module.
pub(crate) trait DmabufLeaseRecoveryStateOps {
    /// Renderer preparation is a retry boundary, including for hidden surfaces.
    fn recover_dma_placeholders(&mut self);

    fn recover_dma(&mut self, index: usize) -> bool;
}

impl DmabufLeaseRecoveryStateOps for State {
    #[inline]
    fn recover_dma_placeholders(&mut self) {
        self.recover_dma_placeholders_with(Self::restore_dma_current);
    }

    #[inline]
    fn recover_dma(&mut self, index: usize) -> bool {
        self.recover_dma_with(index, Self::restore_dma_current)
    }
}

trait DmabufLeaseRecoveryStateLocal {
    fn recover_dma_placeholders_with(
        &mut self,
        recover: impl FnMut(&mut Self, usize, &WlBuffer) -> bool,
    );

    fn restore_dma_current(&mut self, index: usize, buffer: &WlBuffer) -> bool;

    /// True only when the attempt started a copy that still blocks later commits.
    fn recover_dma_with(
        &mut self,
        index: usize,
        recover: impl FnOnce(&mut Self, usize, &WlBuffer) -> bool,
    ) -> bool;
}

impl DmabufLeaseRecoveryStateLocal for State {
    fn recover_dma_placeholders_with(
        &mut self,
        mut recover: impl FnMut(&mut Self, usize, &WlBuffer) -> bool,
    ) {
        for index in 0..self.surfaces.len() {
            self.surfaces[index].dma.request_recovery();
            self.recover_dma_with(index, &mut recover);
        }
    }

    fn restore_dma_current(&mut self, index: usize, buffer: &WlBuffer) -> bool {
        if buffer
            .data::<Image>()
            .is_none_or(|image| image.map.is_some())
        {
            return false;
        }

        if crate::commit::dmabuf::sampled::adopt(self, index, buffer) {
            return true;
        }

        self.import_lease(index, buffer);
        false
    }

    fn recover_dma_with(
        &mut self,
        index: usize,
        recover: impl FnOnce(&mut Self, usize, &WlBuffer) -> bool,
    ) -> bool {
        let Some(buffer) = self.surfaces[index].dma.take_recovery() else {
            return false;
        };

        if recover(self, index, &buffer) {
            let surface = &mut self.surfaces[index];
            surface.dma.replace_placeholder(false);

            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }
        }

        self.surfaces[index].dma.restoring
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
