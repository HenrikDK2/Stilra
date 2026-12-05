use crate::{render::Damage, state::State, trace::Event};
use std::{io, os::fd::AsFd};
use stilra_wlclient::Globals;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::registry_queue_init,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_seat, wl_shm,
        wl_shm_pool, wl_surface,
    },
};

use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_server::{
    Resource,
    protocol::{wl_pointer as server_pointer, wl_surface::WlSurface},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

mod host;
pub use host::Host;

#[derive(Default)]
pub struct HostEvents {
    multi: Vec<multi::HeadEvents>,
    pointer_head: Option<u64>,
    imports: scanout::Imports,
    color: color::Capabilities,
    shm_xr30: Option<wl_shm::Format>,
    pub position: (f64, f64),
    configured: bool,
    pending_size: Option<(i32, i32)>,
    /// Size the host window asked for, applied at the next dispatch.
    requested: Option<(i32, i32)>,
    scaling: scale::HostScale,
    /// Bumped when the host buffers are rebuilt; release events of older ones are stale.
    generation: usize,
    paced: bool,
    displayed: Option<crate::render::direct::DirectPresent>,
    busy: [bool; 2],
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    pointer_inside: bool,
    pub(crate) over: Option<WlSurface>,
    pub(crate) cursor: cursor::HostCursor,
    pub(crate) capture: capture::Capture,
}

struct Slot {
    buffer: wl_buffer::WlBuffer,
    pq: Option<wl_buffer::WlBuffer>,
    memory: stilra_sys::memory::OutputMemory,
    dirty: Damage,
    shade_row: Vec<u8>,
}

pub struct Nested {
    pub conn: Connection,
    queue: EventQueue<State>,
    surface: wl_surface::WlSurface,
    slots: [Slot; 2],
    shm: wl_shm::WlShm,
    overlay: overlay::Overlay,
    scanout: Option<scanout::Scanout>,
}

mod capture;
mod cursor;
mod overlay;
pub mod probe;
mod resize;
mod scale;
mod shared;
use shared::shared_buffer;
impl Nested {
    pub fn connect(s: &mut State) -> Result<Self> {
        s.direct_target = shared::present_path;
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let globals = Globals::new(globals);
        let g = globals.list();
        let q = &queue.handle();
        let comp = g.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=6, ())?;
        let shm = g.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
        let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=3, ())?;
        let seat = g.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
        s.host.cursor.bind(g, q);
        let surface = comp.create_surface(q, ());
        s.host.scaling.bind(&globals, &surface, q, (s.w, s.h));
        let xdg = base.get_xdg_surface(&surface, q, ());
        let top = xdg.get_toplevel(q, ());
        top.set_app_id("wm".into());
        s.host.capture.bind(g, q, &surface, &top, &seat);
        resize::limit_host_size(&top, s);
        surface.commit();

        while !s.host.configured {
            queue.blocking_dispatch(s)?;
        }

        let scanout = scanout::Scanout::new(g, &surface, &mut queue, s)?;

        if scanout.is_none() && s.output_color.take().is_some() {
            s.set_output_color(Default::default());
        }

        s.update_host_geometry();
        let slots = resize::create_slots(&shm, q, s)?;

        Ok(Self {
            conn,
            queue,
            surface,
            slots,
            shm,
            overlay: overlay::Overlay::default(),
            scanout,
        })
    }

    pub fn dispatch(&mut self, s: &mut State) -> Result<()> {
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == io::ErrorKind::WouldBlock => {}
                result => {
                    result?;
                }
            }
        }

        self.queue.dispatch_pending(s)?;

        self.follow_host_size(s)
    }

    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        // Captured input: the host cursor is hidden and the wm draws its own into the
        // composed frame, so no client buffer may go to the host directly.
        let captured = s.host.capture.locked();
        s.host.cursor.sync(s.cursor.shape(), captured);
        s.direct_target = if captured {
            shared::compose_only
        } else {
            shared::present_path
        };

        if s.host.paced {
            return Ok(());
        }

        let Some(i) = s.host.busy.iter().position(|v| !*v) else {
            return Ok(());
        };

        self.overlay.damage(s, captured);
        s.prepare_present();

        let had_damage = !s.dirty.is_empty();

        let gpu = had_damage
            && self.scanout.as_mut().is_some_and(|targets| {
                targets.draw(s, &self.surface, &self.queue.handle(), captured)
            });
        if had_damage && !gpu {
            s.nested_software();

            for r in s.dirty.iter() {
                damage_host_buffer(&self.surface, r);

                for slot in &mut self.slots {
                    slot.dirty.add(r);
                }
            }
        }

        if !gpu && !s.compose() {
            if s.pending_callbacks() {
                s.submit_feedback();
                s.dma_release.submit();
                self.surface.frame(&self.queue.handle(), 0u64);
                self.surface.commit();
                s.host.paced = true;
            }

            return Ok(());
        }

        if !gpu {
            self.attach_software(s, i)?;
        }

        s.host.scaling.place(&self.surface);

        if self.surface.version() < 4 {
            let (width, height) = s.host.scaling.logical;
            self.surface.damage(0, 0, width, height);
        }

        s.seq += 1;
        s.submit_feedback();
        s.dma_release.submit();
        self.surface.frame(&self.queue.handle(), s.seq);
        self.surface.commit();
        s.host.paced = true;
        s.trace.push(Event::Number("frame", s.seq));
        self.conn.flush()?;

        Ok(())
    }

    fn attach_software(&mut self, state: &mut State, index: usize) -> Result<()> {
        let pq = state.output_color.is_some() && self.slots[index].pq.is_some();

        if let Some(scanout) = &mut self.scanout {
            scanout.tag(pq);
        }

        if let Some(frame) = &state.presented {
            let buffer = shared_buffer(&self.shm, &self.queue.handle(), frame);
            self.surface.attach(Some(&buffer), 0, 0);
        } else {
            let slot = &mut self.slots[index];

            for r in slot.dirty.iter() {
                let r = r.clip(state.bounds());

                if pq {
                    let output = state.output_color.as_ref().expect("PQ output");

                    for y in r.y..r.y + r.h {
                        let start = (y * state.w + r.x) as usize;
                        slot.memory
                            .copy_pixels(start, &output.pixels[start..start + r.w as usize]);
                    }
                } else if r.w == state.w {
                    let a = (r.y * state.w * 4) as usize;
                    let end = a + (r.h * state.w * 4) as usize;
                    slot.memory.copy(a, &state.shown_frame()[a..end])?;
                } else if r.w > 0 {
                    for y in r.y..r.y + r.h {
                        let a = ((y * state.w + r.x) * 4) as usize;
                        slot.memory
                            .copy(a, &state.shown_frame()[a..a + r.w as usize * 4])?
                    }
                }
            }

            if state.veil_active() {
                slot.shade(state)?;
            }

            slot.dirty.clear();
            self.overlay.paint(state, &mut slot.memory, pq);

            let buffer = if pq {
                slot.pq.as_ref()
            } else {
                Some(&slot.buffer)
            };
            self.surface.attach(buffer, 0, 0);
            state.host.busy[index] = true;
        }

        Ok(())
    }
}

impl Slot {
    fn shade(&mut self, state: &State) -> Result<()> {
        for damage in self.dirty.iter() {
            for (shade, alpha) in state.veil_areas(damage) {
                let bytes = shade.w as usize * 4;

                for y in shade.y..shade.y + shade.h {
                    let start = ((y * state.w + shade.x) * 4) as usize;
                    self.shade_row.clear();
                    self.shade_row
                        .extend_from_slice(&state.shown_frame()[start..start + bytes]);
                    crate::state::idle::shade_rgb(&mut self.shade_row, alpha);
                    self.memory.copy(start, &self.shade_row)?;
                }
            }
        }

        Ok(())
    }
}

fn damage_host_buffer(surface: &wl_surface::WlSurface, rect: wm_core::layout::Rect) {
    if surface.version() >= 4 {
        surface.damage_buffer(rect.x, rect.y, rect.w, rect.h);
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
macro_rules! events{($m:ident::$t:ident,$data:ty,|$s:ident,$o:ident,$e:ident,$d:ident,$q:ident|$body:block)=>{impl Dispatch<$m::$t,$data> for State{fn event($s:&mut Self,$o:&$m::$t,$e:$m::Event,$d:&$data,_:&Connection,$q:&QueueHandle<Self>)$body}};}
events!(wl_shm::WlShm, (), |state, _object, event, _data, _queue| {
    if let wl_shm::Event::Format {
        format: WEnum::Value(format @ wl_shm::Format::Xrgb2101010),
    } = event
    {
        state.host.color.pq_shm = Some(format);
    }
});
mod color;
mod input;
mod multi;
mod scanout;
events!(wl_shm::WlShm, (), |s, _o, e, _d, _q| {
    if let wl_shm::Event::Format {
        format: WEnum::Value(wl_shm::Format::Xrgb2101010),
    } = e
    {
        s.host.shm_xr30 = Some(wl_shm::Format::Xrgb2101010);
    }
});
events!(xdg_wm_base::XdgWmBase, (), |_s, o, e, _d, _q| {
    if let xdg_wm_base::Event::Ping { serial } = e {
        o.pong(serial)
    }
});
events!(xdg_surface::XdgSurface, (), |s, o, e, _d, _q| {
    if let xdg_surface::Event::Configure { serial } = e {
        o.ack_configure(serial);
        s.host.configured = true;

        if let Some(size) = s.host.pending_size.take() {
            s.host.requested = Some(size);
        }
    }
});
events!(xdg_toplevel::XdgToplevel, (), |s, _o, e, _d, _q| {
    match e {
        xdg_toplevel::Event::Close => s.exit = true,
        xdg_toplevel::Event::Configure { width, height, .. } => {
            resize::request_size(s, width, height)
        }
        _ => {}
    }
});
events!(wl_buffer::WlBuffer, usize, |s, _o, _e, tag, _q| {
    resize::buffer_released(s, *tag)
});
events!(wl_callback::WlCallback, u64, |s, _o, _e, seq, _q| {
    s.host.displayed = s.presented.clone();
    s.host.paced = false;
    s.finish_dma_release();
    s.callbacks(None);

    if *seq != 0 {
        s.trace.push(Event::Number("present", *seq))
    }
});
