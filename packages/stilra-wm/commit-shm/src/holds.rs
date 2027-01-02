//! Holding a client SHM buffer for the renderer to copy on the GPU.
use stilra_sys::event::Poll;
use stilra_sys::time::monotonic_ns;
use stilra_sys_dmabuf::shm_route::Cause;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_commit_model::direct::DirectPresent;
use wm_core_api::layout::Rect;
use wm_gpu::shm_import::ShmImport;
use wm_gpu_model::holds::{Held, Miss};

/// Smallest image worth pinning for the GPU copy.
pub const MIN_PINNED_BYTES: usize = 256 * 1024;

/// Gpu shm holds behaviour of the renderer.
pub trait GpuShmHoldsRenderer {
    /// Holds `attachment` for a GPU copy of `damage` into texture `id` in the next
    /// frame. False when the buffer copies on the CPU.
    fn hold_shm(
        &mut self,
        id: u32,
        attachment: &DirectPresent,
        damage: impl IntoIterator<Item = Rect>,
        bounds: Rect,
        poll: &Poll,
    ) -> bool;
    /// Whether shm buffers are imported at all. False leaves every commit on the
    /// copy path, untouched.
    fn copies_shm(&self) -> bool;
    /// Whether a commit of shm buffer `resource` would be held for a GPU copy.
    fn imports_shm(&mut self, resource: &WlBuffer) -> bool;
    /// Why the last hold or expectation of a commit answered no.
    fn shm_miss(&self) -> Option<Miss>;
    /// The step and errno behind the last `Miss::Refused` answer.
    fn shm_cause(&self) -> Cause;
    /// Copies texture `id`'s held damage on the CPU: a reader or a newer CPU commit
    /// needs it in staging.
    fn flush_shm_hold(&mut self, id: u32) -> std::io::Result<()>;
    /// Whether texture `id` currently holds a client SHM buffer for a GPU copy.
    fn holds_shm(&self, id: u32) -> bool;
}

impl GpuShmHoldsRenderer for wm_state::GpuRenderer {
    #[inline]
    fn hold_shm(
        &mut self,
        id: u32,
        attachment: &DirectPresent,
        damage: impl IntoIterator<Item = Rect>,
        bounds: Rect,
        poll: &Poll,
    ) -> bool {
        // A directly presented frame reads no textures.
        if self.core.direct || !self.copies_shm() {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        // No hold without the timer that bounds its wait.
        if !self.shm_holds.register_timer(poll) {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        let Some(source) = self.shm_holds.source(
            &self.core.shm_import,
            &self.core.canvas,
            attachment.buffer(),
            monotonic_ns(),
        ) else {
            return false;
        };

        let held = Held::new(attachment.clone(), source);

        self.shm_holds
            .hold(id, held, damage, bounds, monotonic_ns());
        self.shm_holds.sync_timer();

        true
    }

    #[inline]
    fn copies_shm(&self) -> bool {
        matches!(self.core.shm_import, ShmImport::Udmabuf(_))
    }

    #[inline]
    fn imports_shm(&mut self, resource: &WlBuffer) -> bool {
        if self.core.direct || !self.copies_shm() {
            self.shm_holds.refuse(Miss::Direct);

            return false;
        }

        self.shm_holds.expects(resource, monotonic_ns())
    }

    #[inline]
    fn shm_miss(&self) -> Option<Miss> {
        self.shm_holds.miss()
    }

    #[inline]
    fn shm_cause(&self) -> Cause {
        self.shm_holds.cause()
    }

    #[inline]
    fn flush_shm_hold(&mut self, id: u32) -> std::io::Result<()> {
        // Every CPU commit and reader asks; most surfaces hold nothing.
        if !self.shm_holds.holds(id) {
            return Ok(());
        }

        let result = self.shm_holds.flush(&mut self.core.canvas, id);
        self.shm_holds.sync_timer();
        result
    }

    #[inline]
    fn holds_shm(&self, id: u32) -> bool {
        self.shm_holds.holds(id)
    }
}

/// Gpu shm holds behaviour of the renderer.
pub trait GpuShmHoldsNearRenderer {
    /// Texture `id` is replaced or gone: its held buffer is released uncopied.
    fn drop_shm_hold(&mut self, id: u32);
}

impl GpuShmHoldsNearRenderer for wm_state::GpuRenderer {
    #[inline]
    fn drop_shm_hold(&mut self, id: u32) {
        self.shm_holds.drop_hold(id);
    }
}
