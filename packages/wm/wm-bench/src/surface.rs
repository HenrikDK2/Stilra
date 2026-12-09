use super::Result;
use crate::surface_mode::{FirstCallback, Mode, requested_progress_frames, requested_size};
use std::io::{self, Write};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_registry, wl_seat, wl_shm, wl_shm_pool,
        wl_surface,
    },
};

use wayland_protocols::wp::tearing_control::v1::client::{
    wp_tearing_control_manager_v1::WpTearingControlManagerV1,
    wp_tearing_control_v1::{PresentationHint, WpTearingControlV1},
};

use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_wm_base};

mod burst;
mod keyboard;
mod progress;
mod subsurface;
mod toplevel;

use toplevel::Activation;

delegate_noop!(Surface: ignore WpTearingControlManagerV1);
delegate_noop!(Surface: ignore WpTearingControlV1);

/// Benchmark client state: one surface, its buffers and the mode driving commits.
pub(crate) struct Surface {
    pub(super) surface: wl_surface::WlSurface,
    buffers: crate::buffers::Buffers,
    shm: wl_shm::WlShm,
    /// Bound when `WM_BENCH_BUFFER=udmabuf|gpu`: buffers go through linux-dmabuf.
    dmabuf: Option<ZwpLinuxDmabufV1>,
    pub(super) mode: Mode,
    first_callback: FirstCallback,
    /// Size from the latest toplevel configure, applied on the next surface configure.
    pending_size: Option<(i32, i32)>,
    /// Activation tracking for `activate-frames`.
    activation: Activation,
    /// Child surface of `subsurface-frames`.
    sub: Option<subsurface::Sub>,
    /// Every buffer is still held by the compositor; commit resumes on release.
    waiting_for_release: bool,
    /// The first frame was committed.
    started: bool,
    /// Frame callbacks left before `progress_frames` is printed.
    callbacks_until_progress: Option<u32>,
    progress_frames: u32,
    /// Bound when `WM_BENCH_SYNCOBJ=1`: commits carry syncobj points.
    sync: Option<crate::syncobj::ExplicitSync>,
    pub(crate) presentation: Option<crate::presentation::Presentation>,
    /// `burst` mode: only the first commit of a burst asks for the next frame callback.
    burst_first: bool,
    /// `WM_BENCH_BUFFER_SCALE`: buffer pixels per surface unit.
    pub(super) buffer_scale: i32,
}

impl Surface {
    /// Attach the next free buffer and commit, or wait for a release.
    pub(super) fn frame(&mut self, queue_handle: &QueueHandle<Self>) {
        if self.mode.has_subsurface() && !self.sub_frame(queue_handle) {
            self.waiting_for_release = true;
            return;
        }

        let frame = self
            .buffers
            .attach(&self.surface, queue_handle, self.sync.as_mut())
            .expect("update frame buffer");
        self.waiting_for_release = frame.is_none();
        let Some(frame) = frame else { return };

        let wants_callback = self.mode.animates()
            || self.mode == Mode::ResizeFrames
            || self.mode == Mode::ActivateFrames
            || self.first_callback == FirstCallback::ReportShown;
        if wants_callback && self.burst_wants_callback() {
            self.surface.frame(queue_handle, ());
        }

        if let Some(presentation) = &mut self.presentation {
            presentation.request(&self.surface, queue_handle, frame.render_fence);
        }

        let commit_stamp = matches!(
            self.mode,
            Mode::Commits | Mode::KeyFrames | Mode::PacingFrames | Mode::ClickFrames
        )
        .then(stilra_sys::time::monotonic_ns);
        self.surface.commit();

        if let Some(commit_stamp) = commit_stamp {
            println!("commit {commit_stamp}");
        }
    }
}

/// Read one stdin line and report whether it equals `expected`.
/// Read errors count as a mismatch.
fn stdin_line_is(expected: &str) -> bool {
    let mut line = String::new();
    io::stdin().read_line(&mut line).is_ok() && line.trim() == expected
}

delegate_noop!(Surface: ignore wl_compositor::WlCompositor);
delegate_noop!(Surface: ignore wl_surface::WlSurface);
delegate_noop!(Surface: ignore wl_shm::WlShm);
delegate_noop!(Surface: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Surface: ignore wl_seat::WlSeat);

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

        if let Some(sub) = &mut state.sub {
            sub.buffers.release(buffer);
        }

        if state.waiting_for_release {
            state.frame(queue_handle);
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Surface {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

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

        if state.extra_mode_callback(queue_handle) {
            return;
        }

        if state.mode.report_driven_frame() {
            return;
        }

        let first_callback = std::mem::replace(&mut state.first_callback, FirstCallback::Commit);

        match first_callback {
            FirstCallback::ReportShown => {
                println!("shown");
                return;
            }
            FirstCallback::WaitForStart => {
                if stdin_line_is("start") {
                    state.frame(queue_handle);
                }

                return;
            }
            FirstCallback::Commit => {}
        }

        if state.mode == Mode::Step {
            println!("shown");

            if stdin_line_is("next") {
                state.frame(queue_handle);
            }

            return;
        }

        state.count_progress();

        if !state.burst_callback(queue_handle) {
            state.frame(queue_handle);
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Surface {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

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

        let redraw = std::mem::take(&mut state.activation.redraw_pending) && state.started;

        if !state.started || resized_still || redraw {
            state.started = true;
            state.frame(queue_handle);

            if state.mode == Mode::ActivateFrames && redraw {
                state.activation.callbacks += 1;
            }
        }
    }
}

/// Run the surface client. `args` are the arguments after `surface`: mode, then
/// the progress frame count.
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

    mode.bind_seat(&seat, queue_handle);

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
    let parts = subsurface::Parts {
        compositor: &compositor,
        shm: &shm,
        dmabuf: dmabuf.as_ref(),
    };

    let sub = subsurface::Sub::for_mode(mode, args, &globals, &parts, &surface, queue_handle)?;
    let xdg_surface = wm_base.get_xdg_surface(&surface, queue_handle, ());
    let top = xdg_surface.get_toplevel(queue_handle, ());

    if args.get(1).is_some_and(|argument| argument == "fullscreen") {
        top.set_fullscreen(None);
    }

    if args.get(1).is_some_and(|argument| argument == "tearing") {
        let manager = globals.bind::<WpTearingControlManagerV1, _, _>(queue_handle, 1..=1, ())?;
        let control = manager.get_tearing_control(&surface, queue_handle, ());
        control.set_presentation_hint(PresentationHint::Async);
        top.set_fullscreen(None);
    }

    surface.commit();
    io::stdout().flush()?;

    let progress_frames = requested_progress_frames(mode, args.get(1))?;
    let mut state = Surface {
        surface,
        buffers,
        shm,
        dmabuf,
        mode,
        first_callback: mode.first_callback_action(),
        pending_size: None,
        activation: Activation::default(),
        sub,
        waiting_for_release: false,
        started: false,
        callbacks_until_progress: mode.counts_progress().then_some(progress_frames),
        progress_frames,
        sync,
        presentation,
        burst_first: true,
        buffer_scale,
    };

    loop {
        queue.blocking_dispatch(&mut state)?;
    }
}
