use super::Result;
use crate::surface_mode::{Mode, requested_size};
use std::io::{self, Write};
use stilra_wlclient::{ignore_registry, noop_core, xdg_ping};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_buffer, wl_callback, wl_compositor, wl_seat, wl_shm, wl_shm_pool, wl_surface},
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_wm_base};

mod keyboard;
mod pointer;
mod toplevel;

/// Benchmark client state: one surface, its buffers and the mode driving commits.
pub(crate) struct Surface {
    pub(super) surface: wl_surface::WlSurface,
    buffers: crate::buffers::Buffers,
    shm: wl_shm::WlShm,
    pub(super) mode: Mode,
    /// Size from the latest toplevel configure, applied on the next surface configure.
    pending_size: Option<(i32, i32)>,
    pending: Pending,
    /// The first frame was committed.
    started: bool,
    /// `suspended` flag of the latest toplevel configure; changes print `suspended 0|1`.
    suspended: bool,
    /// `WM_BENCH_BUFFER_SCALE`: buffer pixels per surface unit.
    pub(super) buffer_scale: i32,
}

/// Echo events are countable even while both buffers are busy. Animation only
/// needs one outstanding callback, and a resize may replace a blocked redraw.
#[derive(Default)]
struct Pending(usize);

impl Pending {
    fn request(&mut self, mode: Mode) {
        self.0 = if mode == Mode::Echo {
            self.0
                .checked_add(1)
                .expect("too many pending input events")
        } else {
            1
        };
    }

    fn drain(&mut self, mut commit: impl FnMut() -> bool) {
        while self.0 != 0 && commit() {
            self.0 -= 1;
        }
    }
}

impl Surface {
    /// An input event: commit new content in echo mode.
    pub(super) fn echo(&mut self, queue_handle: &QueueHandle<Self>) {
        if self.mode == Mode::Echo && self.started {
            self.frame(queue_handle);
        }
    }

    /// Attach the next free buffer and commit, or wait for a release.
    pub(super) fn frame(&mut self, queue_handle: &QueueHandle<Self>) {
        self.pending.request(self.mode);
        self.drain(queue_handle);
    }

    fn drain(&mut self, queue_handle: &QueueHandle<Self>) {
        self.pending.drain(|| {
            if !self
                .buffers
                .attach(&self.surface, self.buffer_scale)
                .expect("update frame buffer")
            {
                return false;
            }

            if self.mode.animates() {
                self.surface.frame(queue_handle, ());
            }

            self.surface.commit();
            true
        });
    }
}

noop_core!(
    Surface: wl_compositor::WlCompositor, wl_surface::WlSurface, wl_shm::WlShm,
    wl_shm_pool::WlShmPool, wl_seat::WlSeat
);

impl Dispatch<wl_buffer::WlBuffer, ()> for Surface {
    fn event(
        state: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        state.buffers.release(buffer);

        state.drain(queue_handle);
    }
}

ignore_registry!(Surface);

impl Dispatch<wl_callback::WlCallback, ()> for Surface {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        if state.mode.animates() {
            state.frame(queue_handle);
        }
    }
}

xdg_ping!(Surface);

impl Dispatch<xdg_surface::XdgSurface, ()> for Surface {
    fn event(
        state: &mut Self,
        xdg_surface: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        queue_handle: &QueueHandle<Self>,
    ) {
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };

        xdg_surface.ack_configure(serial);

        let new_size = state
            .pending_size
            .take()
            .filter(|size| *size != state.buffers.size);
        if let Some(size) = new_size {
            state.buffers = crate::buffers::Buffers::new(
                &state.shm,
                queue_handle,
                size,
                state.mode.varies(),
                Some(&state.buffers.atlas),
            )
            .expect("resize benchmark buffers");
        }

        let resized_still = new_size.is_some() && !state.mode.animates();

        if !state.started || resized_still {
            state.started = true;
            state.frame(queue_handle);
        }
    }
}

/// Run the surface client. `args` are the arguments after `surface`: mode, then an option.
pub(super) fn run(args: &[String]) -> Result<()> {
    let conn = super::private_connection()?;
    let (globals, mut queue) = registry_queue_init::<Surface>(&conn)?;
    let queue_handle = &queue.handle();
    let (compositor, buffer_scale) = crate::surface_mode::bind_compositor(&globals, queue_handle)?;
    let shm = globals.bind::<wl_shm::WlShm, _, _>(queue_handle, 1..=1, ())?;
    let wm_base = globals.bind::<xdg_wm_base::XdgWmBase, _, _>(queue_handle, 1..=6, ())?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(queue_handle, 1..=1, ())?;
    let size = requested_size()?;
    let mode = Mode::parse(args.first().map(String::as_str));

    seat.get_keyboard(queue_handle, ());
    seat.get_pointer(queue_handle, ());

    let buffers = crate::buffers::Buffers::new(&shm, queue_handle, size, mode.varies(), None)?;
    let surface = crate::surface_mode::scaled_surface(&compositor, queue_handle, buffer_scale);
    let xdg_surface = wm_base.get_xdg_surface(&surface, queue_handle, ());
    let top = xdg_surface.get_toplevel(queue_handle, ());

    toplevel::configure(&top, args.get(1).map(String::as_str));
    surface.commit();
    io::stdout().flush()?;

    let mut state = Surface {
        surface,
        buffers,
        shm,
        mode,
        pending_size: None,
        pending: Pending::default(),
        started: false,
        suspended: false,
        buffer_scale,
    };

    loop {
        queue.blocking_dispatch(&mut state)?;
    }
}

#[test]
fn echo_commits_every_event_across_backpressure() {
    let mut pending = Pending::default();
    let mut available = 2usize;
    let mut commits = 0;
    let mut submit = || {
        let Some(left) = available.checked_sub(1) else {
            return false;
        };

        available = left;
        commits += 1;
        true
    };

    for _ in 0..20 {
        pending.request(Mode::Echo);
        pending.drain(&mut submit);
    }

    assert_eq!(commits, 2);

    for _ in 0..18 {
        let mut released = true;
        pending.drain(|| {
            if !released {
                return false;
            }

            released = false;
            commits += 1;
            true
        });
    }

    pending.drain(|| panic!("no phantom commits"));
    assert_eq!(commits, 20);
}
