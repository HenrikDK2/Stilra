use super::Result;
use crate::surface_mode::{Mode, requested_size};
use std::io::{self, Write};
use stilra_wlclient::{ignore_registry, noop_core, xdg_ping};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_buffer, wl_callback, wl_compositor, wl_seat, wl_shm, wl_shm_pool, wl_surface},
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_wm_base};

mod keyboard;
mod toplevel;

/// Benchmark client state: one surface, its buffers and the mode driving commits.
pub(crate) struct Surface {
    pub(super) surface: wl_surface::WlSurface,
    buffers: crate::buffers::Buffers,
    shm: wl_shm::WlShm,
    /// Bound when `WM_BENCH_BUFFER=udmabuf|gpu`: buffers go through linux-dmabuf.
    dmabuf: Option<ZwpLinuxDmabufV1>,
    pub(super) mode: Mode,
    /// Size from the latest toplevel configure, applied on the next surface configure.
    pending_size: Option<(i32, i32)>,
    /// Every buffer is still held by the compositor; commit resumes on release.
    waiting_for_release: bool,
    /// The first frame was committed.
    started: bool,
    /// `suspended` flag of the latest toplevel configure; changes print `suspended 0|1`.
    suspended: bool,
    /// Bound when `WM_BENCH_SYNCOBJ=1`: commits carry syncobj points.
    sync: Option<crate::syncobj::ExplicitSync>,
    pub(crate) presentation: Option<crate::presentation::Presentation>,
    /// `WM_BENCH_BUFFER_SCALE`: buffer pixels per surface unit.
    pub(super) buffer_scale: i32,
}

impl Surface {
    /// Attach the next free buffer and commit, or wait for a release.
    pub(super) fn frame(&mut self, queue_handle: &QueueHandle<Self>) {
        let frame = self
            .buffers
            .attach(&self.surface, queue_handle, self.sync.as_mut())
            .expect("update frame buffer");
        self.waiting_for_release = frame.is_none();
        let Some(frame) = frame else { return };

        if self.mode.animates() {
            self.surface.frame(queue_handle, ());
        }

        if let Some(presentation) = &mut self.presentation {
            presentation.request(&self.surface, queue_handle, frame.render_fence);
        }

        self.surface.commit();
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

        if state.waiting_for_release {
            state.frame(queue_handle);
        }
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
        if let Some(presentation) = &mut state.presentation {
            presentation.callback();
            return;
        }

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
                state.mode.animates(),
                Some(&state.buffers.atlas),
                state.dmabuf.as_ref(),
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

    if crate::gpu::requested() {
        crate::gpu::advertise(&conn, &globals)?;
    }

    let dmabuf = if crate::udmabuf::requested() || crate::gpu::requested() {
        Some(globals.bind::<ZwpLinuxDmabufV1, _, _>(queue_handle, 2..=4, ())?)
    } else {
        None
    };
    let buffers = crate::buffers::Buffers::new(
        &shm,
        queue_handle,
        size,
        mode.animates(),
        None,
        dmabuf.as_ref(),
    )?;
    let surface = crate::surface_mode::scaled_surface(&compositor, queue_handle, buffer_scale);
    let game = crate::gpu::renders();
    let sync = (game || crate::syncobj::requested())
        .then(|| crate::syncobj::ExplicitSync::new(&globals, queue_handle, &surface))
        .transpose()?;
    let presentation = if game {
        Some(crate::presentation::Presentation::new(globals.bind(
            queue_handle,
            2..=2,
            (),
        )?))
    } else {
        None
    };
    let xdg_surface = wm_base.get_xdg_surface(&surface, queue_handle, ());
    let top = xdg_surface.get_toplevel(queue_handle, ());

    toplevel::configure(&top, args.get(1).map(String::as_str));
    surface.commit();
    io::stdout().flush()?;

    let mut state = Surface {
        surface,
        buffers,
        shm,
        dmabuf,
        mode,
        pending_size: None,
        waiting_for_release: false,
        started: false,
        suspended: false,
        sync,
        presentation,
        buffer_scale,
    };

    loop {
        queue.blocking_dispatch(&mut state)?;
    }
}
