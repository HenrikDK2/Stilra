//! Host window size changes: the host buffers are rebuilt at the new size and the
//! compositor output follows.

use super::*;

/// Smallest size the host window may be dragged to.
pub(super) const MIN_SIZE: (i32, i32) = (320, 200);

/// Lets the host resize the window down to `MIN_SIZE`, or less when the initial
/// size (`--size`) is smaller. No maximum: `--size` only picks the initial size.
pub(super) fn limit_host_size(top: &xdg_toplevel::XdgToplevel, state: &State) {
    top.set_min_size(MIN_SIZE.0.min(state.w), MIN_SIZE.1.min(state.h));
}

impl Slot {
    /// Shared-memory buffer and pool for one of the two presented frames.
    fn create(
        shm: &wl_shm::WlShm,
        queue: &QueueHandle<State>,
        state: &State,
        tag: usize,
    ) -> io::Result<Self> {
        let (memory, file) = stilra_sys::memory::OutputMemory::wayland_pool(state.frame.len())?;
        let pool = shm.create_pool(file.as_fd(), state.frame.len() as i32, queue, ());
        let buffer = pool.create_buffer(
            0,
            state.w,
            state.h,
            state.w * 4,
            wl_shm::Format::Xrgb8888,
            queue,
            tag,
        );
        let pq = state
            .host
            .color
            .pq_shm
            .filter(|_| state.output_color.is_some())
            .map(|format| pool.create_buffer(0, state.w, state.h, state.w * 4, format, queue, tag));
        pool.destroy();

        let mut dirty = Damage::new(state.w, state.h);
        dirty.add(state.bounds());

        Ok(Self {
            buffer,
            pq,
            memory,
            dirty,
            shade_row: Vec::new(),
        })
    }
}

/// Buffer event data: the buffer generation and the slot index.
fn slot_tag(generation: usize, index: usize) -> usize {
    generation * 2 + index
}

/// A host release event; releases of replaced buffers are stale.
pub(super) fn buffer_released(state: &mut State, tag: usize) {
    if tag / 2 == state.host.generation {
        state.host.busy[tag % 2] = false;
    }
}

/// A host configure; zero means the host leaves the size to the client.
pub(super) fn request_size(state: &mut State, width: i32, height: i32) {
    state.host.pending_size = (width > 0 && height > 0).then_some((width, height));
}

pub(super) fn create_slots(
    shm: &wl_shm::WlShm,
    queue: &QueueHandle<State>,
    state: &State,
) -> io::Result<[Slot; 2]> {
    let generation = state.host.generation;

    Ok([
        Slot::create(shm, queue, state, slot_tag(generation, 0))?,
        Slot::create(shm, queue, state, slot_tag(generation, 1))?,
    ])
}

impl Nested {
    /// Applies a size the host asked for, if it differs from the output.
    pub(super) fn follow_host_size(&mut self, state: &mut State) -> Result<()> {
        state.update_host_geometry();
        self.resize_slots(state)
    }

    pub(super) fn resize_slots(&mut self, state: &mut State) -> Result<()> {
        let size = (state.w, state.h);

        if self.slot_size == size {
            return Ok(());
        }

        // Release events of the old buffers are ignored from here on.
        state.host.generation += 1;
        state.host.busy = [false; 2];
        state.host.displayed = None;

        let slots = create_slots(&self.shm, &self.queue.handle(), state)?;
        self.slot_size = size;

        for old in std::mem::replace(&mut self.slots, slots) {
            old.buffer.destroy();

            if let Some(buffer) = old.pq {
                buffer.destroy();
            }
        }

        self.overlay.reset();

        if let Some(scanout) = &mut self.scanout {
            scanout.reset(state);
        }

        Ok(())
    }
}
