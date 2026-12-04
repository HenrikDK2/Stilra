use crate::{render::Damage, state::State, trace::Event};
use std::{io, os::fd::AsFd};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_server::{
    Resource,
    protocol::{wl_pointer as server_pointer, wl_surface::WlSurface},
};
use wm_core::layout::Rect;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default)]
pub struct HostEvents {
    pub position: (f64, f64),
    configured: bool,
    paced: bool,
    busy: [bool; 2],
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    pub(crate) over: Option<WlSurface>,
}
struct Slot {
    buffer: wl_buffer::WlBuffer,
    memory: wm_sys::memory::OutputMemory,
    dirty: Damage,
}
pub struct Nested {
    pub conn: Connection,
    queue: EventQueue<State>,
    surface: wl_surface::WlSurface,
    slots: [Slot; 2],
}
impl Nested {
    pub fn connect(s: &mut State) -> Result<Self> {
        let conn = Connection::connect_to_env()?;
        let (g, mut queue) = registry_queue_init::<State>(&conn)?;
        let q = &queue.handle();
        let comp = g.bind::<wl_compositor::WlCompositor, _, _>(q, 1..=4, ())?;
        let shm = g.bind::<wl_shm::WlShm, _, _>(q, 1..=1, ())?;
        let base = g.bind::<xdg_wm_base::XdgWmBase, _, _>(q, 1..=3, ())?;
        let _seat = g.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
        let surface = comp.create_surface(q, ());
        let xdg = base.get_xdg_surface(&surface, q, ());
        let top = xdg.get_toplevel(q, ());
        top.set_title("wm".into());
        top.set_app_id("wm".into());
        top.set_min_size(s.w, s.h);
        top.set_max_size(s.w, s.h);
        surface.commit();
        let slot = |i: usize| -> io::Result<Slot> {
            let (memory, file) = wm_sys::memory::OutputMemory::new(s.frame.len())?;
            let pool = shm.create_pool(file.as_fd(), s.frame.len() as i32, q, ());
            let buffer = pool.create_buffer(0, s.w, s.h, s.w * 4, wl_shm::Format::Xrgb8888, q, i);
            pool.destroy();
            let mut dirty = Damage::new(s.w, s.h);
            dirty.add(s.bounds());
            Ok(Slot {
                buffer,
                memory,
                dirty,
            })
        };
        let slots = [slot(0)?, slot(1)?];
        while !s.host.configured {
            queue.blocking_dispatch(s)?;
        }
        Ok(Self {
            conn,
            queue,
            surface,
            slots,
        })
    }
    pub fn dispatch(&mut self, s: &mut State) -> Result<()> {
        if let Some(read) = self.queue.prepare_read() {
            read.read()?;
        }
        self.queue.dispatch_pending(s)?;
        Ok(())
    }
    pub fn draw(&mut self, s: &mut State) -> Result<()> {
        if s.host.paced {
            return Ok(());
        }
        let Some(i) = s.host.busy.iter().position(|v| !*v) else {
            return Ok(());
        };
        for r in s.dirty.iter() {
            self.surface.damage(r.x, r.y, r.w, r.h);
            for slot in &mut self.slots {
                slot.dirty.add(r)
            }
        }
        if !s.compose() {
            if s.pending_callbacks() {
                self.surface.frame(&self.queue.handle(), 0u64);
                self.surface.commit();
                s.host.paced = true;
            }
            return Ok(());
        }
        let slot = &mut self.slots[i];
        for r in slot.dirty.iter() {
            let r = r.clip(s.bounds());
            if r.w == s.w {
                let a = (r.y * s.w * 4) as usize;
                let end = a + (r.h * s.w * 4) as usize;
                slot.memory.copy(a, &s.frame[a..end])?;
            } else if r.w > 0 {
                for y in r.y..r.y + r.h {
                    let a = ((y * s.w + r.x) * 4) as usize;
                    slot.memory.copy(a, &s.frame[a..a + r.w as usize * 4])?
                }
            }
        }
        slot.dirty.clear();
        self.surface.attach(Some(&slot.buffer), 0, 0);
        s.seq += 1;
        self.surface.frame(&self.queue.handle(), s.seq);
        self.surface.commit();
        s.host.busy[i] = true;
        s.host.paced = true;
        s.trace.push(Event::Number("frame", s.seq));
        self.conn.flush()?;
        Ok(())
    }
}
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
macro_rules! events{($m:ident::$t:ident,$data:ty,|$s:ident,$o:ident,$e:ident,$d:ident,$q:ident|$body:block)=>{impl Dispatch<$m::$t,$data> for State{fn event($s:&mut Self,$o:&$m::$t,$e:$m::Event,$d:&$data,_:&Connection,$q:&QueueHandle<Self>)$body}};}
events!(
    wl_registry::WlRegistry,
    GlobalListContents,
    |_s, _o, _e, _d, _q| {}
);
events!(xdg_wm_base::XdgWmBase, (), |_s, o, e, _d, _q| {
    if let xdg_wm_base::Event::Ping { serial } = e {
        o.pong(serial)
    }
});
events!(xdg_surface::XdgSurface, (), |s, o, e, _d, _q| {
    if let xdg_surface::Event::Configure { serial } = e {
        o.ack_configure(serial);
        s.host.configured = true
    }
});
events!(xdg_toplevel::XdgToplevel, (), |s, _o, e, _d, _q| {
    if let xdg_toplevel::Event::Close = e {
        s.exit = true
    }
});
events!(wl_buffer::WlBuffer, usize, |s, _o, _e, i, _q| {
    s.host.busy[*i] = false
});
events!(wl_callback::WlCallback, u64, |s, _o, _e, seq, _q| {
    s.host.paced = false;
    s.callbacks();
    if *seq != 0 {
        s.trace.push(Event::Number("present", *seq))
    }
});
events!(wl_seat::WlSeat, (), |s, o, e, _d, q| {
    if let wl_seat::Event::Capabilities {
        capabilities: WEnum::Value(c),
    } = e
    {
        if c.contains(wl_seat::Capability::Keyboard) {
            if s.host.keyboard.is_none() {
                s.host.keyboard = Some(o.get_keyboard(q, ()))
            }
        } else if let Some(k) = s.host.keyboard.take()
            && k.version() >= 3
        {
            k.release()
        }
        if c.contains(wl_seat::Capability::Pointer) {
            if s.host.pointer.is_none() {
                s.host.pointer = Some(o.get_pointer(q, ()))
            }
        } else if let Some(p) = s.host.pointer.take()
            && p.version() >= 3
        {
            p.release()
        }
    }
});
events!(wl_keyboard::WlKeyboard, (), |s, _o, e, _d, _q| {
    use wl_keyboard::Event::*;
    match e {
        Keymap {
            format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
            fd,
            size,
        } => s.set_keymap(fd.into(), size),
        Modifiers {
            mods_depressed,
            mods_latched,
            mods_locked,
            group,
            ..
        } => s.modifiers([mods_depressed, mods_latched, mods_locked, group]),
        Key {
            time,
            key,
            state: WEnum::Value(state),
            ..
        } => s.key(time, key, state == wl_keyboard::KeyState::Pressed),
        Leave { .. } => s.reset_input(),
        _ => {}
    }
});
events!(wl_pointer::WlPointer, (), |s, _o, e, _d, _q| {
    use wl_pointer::Event::*;
    s.serial = s.serial.wrapping_add(1);
    match e {
        Enter {
            surface_x,
            surface_y,
            ..
        } => s.motion(0, surface_x, surface_y),
        Motion {
            time,
            surface_x,
            surface_y,
        } => s.motion(time, surface_x, surface_y),
        Leave { .. } => s.pointer_leave(),
        Button {
            time,
            button,
            state: WEnum::Value(value),
            ..
        } => s.pointer_button(
            time,
            button,
            if value == wl_pointer::ButtonState::Pressed {
                server_pointer::ButtonState::Pressed
            } else {
                server_pointer::ButtonState::Released
            },
        ),
        Axis {
            time,
            axis: WEnum::Value(axis),
            value,
        } => {
            for p in s.pointer_targets() {
                p.axis(
                    time,
                    if axis == wl_pointer::Axis::VerticalScroll {
                        server_pointer::Axis::VerticalScroll
                    } else {
                        server_pointer::Axis::HorizontalScroll
                    },
                    value,
                );
                if p.version() >= 5 {
                    p.frame()
                }
            }
        }
        _ => {}
    }
});
impl State {
    pub fn pointer_button(&mut self, time: u32, button: u32, value: server_pointer::ButtonState) {
        let down = value == server_pointer::ButtonState::Pressed;
        if down && self.drag.is_none() {
            self.route_pointer(time, false);
        }
        if self.drag_button(button, value == server_pointer::ButtonState::Pressed) {
            return;
        }
        if value == server_pointer::ButtonState::Pressed {
            self.grab_serial = Some(self.serial);
            if self.focused != self.host.over && self.dismiss_popup() {
                return;
            }
        }
        for p in self.pointer_targets() {
            p.button(self.serial, time, button, value);
            if p.version() >= 5 {
                p.frame()
            }
        }
        if !down && self.drag.is_none() {
            self.route_pointer(time, false);
        }
    }
    pub fn pointer_targets(&self) -> impl Iterator<Item = &server_pointer::WlPointer> {
        self.pointers.iter().filter(|p| {
            self.host
                .over
                .as_ref()
                .is_some_and(|s| p.id().same_client_as(&s.id()))
        })
    }
    fn pointer_leave(&mut self) {
        if let Some(old) = &self.host.over
            && old.is_alive()
        {
            for p in self.pointer_targets() {
                p.leave(self.serial, old);
                if p.version() >= 5 {
                    p.frame()
                }
            }
        }
        self.host.over = None;
    }
    pub fn motion(&mut self, time: u32, x: f64, y: f64) {
        self.host.position = (x, y);
        if self.drag_motion(x as i32, y as i32) {
            return;
        }
        self.route_pointer(time, true);
    }
    fn route_pointer(&mut self, time: u32, send_motion: bool) {
        let (x, y) = self.host.position;
        let point = Rect::new(x.floor() as i32, y.floor() as i32, 1, 1);
        let target = self
            .surfaces
            .iter()
            .filter(|s| s.rect.is_some() && s.content().clip(point) == point)
            .max_by_key(|s| {
                (
                    s.layer.is_some(),
                    self.model.stack().position(|id| Some(id) == s.stack_root),
                    s.id,
                )
            })
            .map(|s| (s.obj.clone(), s.content()));
        if self.host.over.as_ref() != target.as_ref().map(|(s, _)| s) {
            self.pointer_leave();
            if let Some((obj, r)) = target {
                self.host.over = Some(obj.clone());
                for p in self.pointer_targets() {
                    p.enter(self.serial, &obj, x - f64::from(r.x), y - f64::from(r.y));
                    if p.version() >= 5 {
                        p.frame()
                    }
                }
            }
        } else if send_motion && let Some((_, r)) = target {
            for p in self.pointer_targets() {
                p.motion(time, x - f64::from(r.x), y - f64::from(r.y));
                if p.version() >= 5 {
                    p.frame()
                }
            }
        }
    }
}
