//! A toplevel that keeps drawing while it opens, like a terminal, for the open
//! animation flows.
//!
//! `open shm|dma|gpu [resize]` maps a toplevel whose top half is gray `TOP`
//! and bottom half gray `BOTTOM`, every row one color, then commits a fresh
//! buffer on each of its next `COMMITS` frame callbacks, so commits land while
//! the window still animates. `shm` buffers are ARGB, `dma` buffers XRGB
//! udmabufs, `gpu` buffers ARGB device images wm cannot map. Buffers have the
//! configured size (80x64 for 0x0); with `resize` every buffer after the first
//! is 20 px narrower and shorter, like a terminal rounding to its cell grid.
//!
//! Prints `entered` on keyboard focus and `settled` after its last commit.
//! Asked to close, it unmaps, waits until wm has handled that, prints
//! `closed` and exits.
use super::*;
#[path = "open_memory.rs"]
mod memory;
use memory::Memory;
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1 as params, zwp_linux_dmabuf_v1 as manager,
};

const COMMITS: usize = 8;

/// One client buffer and its backing memory.
struct Slot {
    buffer: wl_buffer::WlBuffer,
    size: (i32, i32),
    /// Attached and not yet released by wm.
    busy: bool,
    _memory: Box<dyn std::any::Any>,
}

struct Window {
    surface: wl_surface::WlSurface,
    memory: Memory,
    resize: bool,
    configured: (i32, i32),
    commits: usize,
    /// wm asked the window to close.
    closing: bool,
    /// Every buffer made so far; buffers live until the client exits.
    buffers: Vec<Slot>,
}

impl Window {
    fn size(&self) -> (i32, i32) {
        let (width, height) = self.configured;

        let (width, height) = if width == 0 || height == 0 {
            (80, 64)
        } else {
            (width.min(320), height.min(240))
        };

        if self.resize && self.commits > 0 {
            return (width - 20, height - 20);
        }

        (width, height)
    }

    fn commit(&mut self, handle: &QueueHandle<Self>) {
        let size = self.size();

        // Reuse a released buffer of this size, like a GL swapchain.
        let free = self
            .buffers
            .iter()
            .position(|slot| slot.size == size && !slot.busy);

        let index = if let Some(index) = free {
            index
        } else {
            let Ok((buffer, memory)) = self.memory.buffer(size, handle) else {
                std::process::exit(1);
            };

            self.buffers.push(Slot {
                buffer,
                size,
                busy: false,
                _memory: memory,
            });

            self.buffers.len() - 1
        };

        let slot = &mut self.buffers[index];
        slot.busy = true;
        self.surface.attach(Some(&slot.buffer), 0, 0);

        // After the first frame only a cursor-sized strip changes.
        if self.commits == 0 {
            self.surface.damage_buffer(0, 0, size.0, size.1);
        } else {
            self.surface.damage_buffer(0, size.1 / 4, size.0, 1);
        }

        self.surface.frame(handle, ());
        self.surface.commit();
        self.commits += 1;
    }
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let kind = std::env::args().nth(2).unwrap_or_default();
    let resize = std::env::args().nth(3).as_deref() == Some("resize");

    let (_, globals, mut queue) = harness::connect::<Window>()?;
    let q = &queue.handle();
    let compositor: wl_compositor::WlCompositor = globals.bind(q, 1..=4, ())?;
    let seat: wl_seat::WlSeat = globals.bind(q, 1..=5, ())?;
    let base: xdg_wm_base::XdgWmBase = globals.bind(q, 1..=1, ())?;
    seat.get_keyboard(q, ());

    let memory = Memory::open(&kind, &globals, q)?;

    let surface = compositor.create_surface(q, ());
    let xdg = base.get_xdg_surface(&surface, q, ());
    xdg.get_toplevel(q, ());
    surface.commit();

    let mut window = Window {
        surface,
        memory,
        resize,
        configured: (0, 0),
        commits: 0,
        closing: false,
        buffers: Vec::new(),
    };

    while !window.closing {
        queue.blocking_dispatch(&mut window)?;
    }

    window.surface.attach(None, 0, 0);
    window.surface.commit();
    queue.roundtrip(&mut window)?;
    eprintln!("closed");

    Ok(())
}

impl Dispatch<wl_callback::WlCallback, ()> for Window {
    fn event(
        window: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if !matches!(event, wl_callback::Event::Done { .. }) {
            return;
        }

        if window.commits <= COMMITS {
            window.commit(handle);
        }

        if window.commits == COMMITS + 1 {
            eprintln!("settled");
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Window {
    fn event(
        window: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                window.configured = (width, height);
            }
            xdg_toplevel::Event::Close => window.closing = true,
            _ => {}
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        let xdg_surface::Event::Configure { serial } = event else {
            return;
        };

        xdg.ack_configure(serial);

        // Later configures are answered on the next frame callback.
        if window.commits == 0 {
            window.commit(handle);
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Window {
    fn event(
        _: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Enter { .. } = event {
            eprintln!("entered");
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Window {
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

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Window {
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

impl Dispatch<params::ZwpLinuxBufferParamsV1, ()> for Window {
    fn event(
        _: &mut Self,
        _: &params::ZwpLinuxBufferParamsV1,
        event: params::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let params::Event::Failed = event {
            eprintln!("import failed");
            std::process::exit(1);
        }
    }
}

delegate_noop!(Window: ignore wl_compositor::WlCompositor);
delegate_noop!(Window: ignore wl_shm::WlShm);
delegate_noop!(Window: ignore wl_shm_pool::WlShmPool);
impl Dispatch<wl_buffer::WlBuffer, ()> for Window {
    fn event(
        window: &mut Self,
        buffer: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(slot) = window
            .buffers
            .iter_mut()
            .find(|slot| &slot.buffer == buffer)
        {
            slot.busy = false;
        }
    }
}
delegate_noop!(Window: ignore wl_surface::WlSurface);
delegate_noop!(Window: ignore wl_seat::WlSeat);
delegate_noop!(Window: ignore manager::ZwpLinuxDmabufV1);
