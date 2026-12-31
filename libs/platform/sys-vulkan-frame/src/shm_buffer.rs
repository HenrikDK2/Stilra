use super::QuadPipelines;
use super::ffi::*;
use std::ptr::null;
use std::rc::Rc;

/// A dma-buf imported as a transfer-source buffer. Clones are cheap; the canvas
/// keeps one until each frame that copied from it completes.
#[derive(Clone)]
pub struct ShmSource(pub(crate) Rc<Imported>);

pub struct Imported {
    pub graphics: Rc<QuadPipelines>,
    pub buffer: Handle,
    pub memory: Handle,
    pub len: u64,
}

impl ShmSource {
    #[inline]
    pub fn new(imported: Imported) -> Self {
        Self(Rc::new(imported))
    }

    #[inline]
    pub fn imported(&self) -> &Imported {
        &self.0
    }

    /// Imported bytes.
    #[inline]
    pub fn len(&self) -> u64 {
        self.0.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0.len == 0
    }
}

impl Drop for Imported {
    fn drop(&mut self) {
        let device = self.graphics.device.device();
        let functions = &self.graphics.functions;

        // SAFETY: the canvas holds a clone until submissions using the buffer finish.
        // Missing handles are null. Freeing the memory closes the imported dma-buf.
        unsafe {
            (functions.destroy_buffer)(device, self.buffer, null());
            super::alloc_tag::release(self.memory);
            (functions.free_memory)(device, self.memory, null());
        }
    }
}
