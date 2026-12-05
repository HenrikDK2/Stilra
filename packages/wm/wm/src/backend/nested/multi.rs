//! One independently paced host surface and pair of shm slots per output.

use super::*;
use crate::handlers::presentation::Frame;
use wm_core::layout::Rect;

mod events;
mod slots;

pub(super) struct HeadEvents {
    id: u32,
    token: u64,
    configured: bool,
    size: Option<(i32, i32)>,
    busy: [bool; 2],
    paced: bool,
    generation: u64,
    area: Rect,
    damage: Damage,
}

struct Window {
    token: u64,
    surface: wl_surface::WlSurface,
    transform: stilra_scale::Transform,
    xdg: xdg_surface::XdgSurface,
    top: xdg_toplevel::XdgToplevel,
    color: Option<color::Surface>,
    hdr: bool,
    tagged_hdr: bool,
    shade_pq: Vec<u32>,
    slots: Option<[Slot; 2]>,
    area: Rect,
}

impl Drop for Window {
    fn drop(&mut self) {
        self.free_slots();

        if let Some(color) = &self.color {
            color.destroy();
        }

        self.top.destroy();
        self.xdg.destroy();
        self.surface.destroy();
    }
}

pub struct Multi {
    pub conn: Connection,
    queue: EventQueue<State>,
    compositor: wl_compositor::WlCompositor,
    shm: wl_shm::WlShm,
    shell: xdg_wm_base::XdgWmBase,
    windows: Vec<Window>,
    pq: Option<color::Pq>,
    next_token: u64,
}

impl HostEvents {
    pub(crate) fn record_damage(&mut self, damage: &Damage) {
        for head in &mut self.multi {
            let area = head.area;

            for rect in damage.iter().map(|rect| rect.clip(area)) {
                if rect.w > 0 && rect.h > 0 {
                    head.damage
                        .add(Rect::new(rect.x - area.x, rect.y - area.y, rect.w, rect.h));
                }
            }
        }
    }
}

impl Multi {
    pub fn connect(state: &mut State) -> Result<Self> {
        let conn = Connection::connect_to_env()?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
        let q = &queue.handle();
        globals.bind::<wl_seat::WlSeat, _, _>(q, 1..=5, ())?;
        state.host.cursor.bind(&globals, q);
        let shm = globals.bind(q, 1..=1, ())?;
        let pq = color::Pq::probe(&globals, &mut queue, state)?
            .filter(|_| state.host.color.pq_shm.is_some());
        state.direct_target = shared::compose_only;

        Ok(Self {
            conn,
            compositor: globals.bind(q, 4..=6, ())?,
            shm,
            shell: globals.bind(q, 1..=3, ())?,
            queue,
            windows: Vec::new(),
            pq,
            next_token: 0,
        })
    }

    pub fn supports_hdr(&self) -> bool {
        self.pq.is_some()
    }

    pub fn dispatch(&mut self, state: &mut State) -> Result<()> {
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == io::ErrorKind::WouldBlock => {}
                result => {
                    result?;
                }
            }
        }

        self.queue.dispatch_pending(state)?;
        state.apply_nested_head_sizes();

        Ok(())
    }

    fn sync_windows(&mut self, state: &mut State) {
        for window in &self.windows {
            if state
                .host
                .multi
                .iter()
                .any(|head| head.token == window.token && state.output_by_id(head.id).is_none())
            {
                state.cancel_head(window.token);
            }
        }

        let outputs = &state.outputs;
        state
            .host
            .multi
            .retain(|head| outputs.iter().any(|output| output.id == head.id));
        self.windows.retain(|window| {
            state
                .host
                .multi
                .iter()
                .any(|head| head.token == window.token)
        });
        let q = self.queue.handle();

        for output in outputs {
            if state.host.multi.iter().any(|head| head.id == output.id) {
                continue;
            }

            self.next_token += 1;
            let token = self.next_token;
            let surface = self.compositor.create_surface(&q, token);
            let xdg = self.shell.get_xdg_surface(&surface, &q, token);
            let top = xdg.get_toplevel(&q, token);
            top.set_app_id("wm".into());
            top.set_title(output.name.clone());
            let color = self.pq.as_ref().map(|pq| pq.surface(&surface, &q));
            surface.commit();
            let area = output.canvas;

            self.windows.push(Window {
                token,
                surface,
                transform: Default::default(),
                xdg,
                top,
                area,
                color,
                hdr: false,
                tagged_hdr: false,
                shade_pq: Vec::new(),
                slots: None,
            });
            state.host.multi.push(HeadEvents {
                id: output.id,
                token,
                configured: false,
                size: None,
                busy: [false; 2],
                paced: false,
                generation: 0,
                area,
                damage: Damage::full(area.w, area.h),
            });
        }
    }

    pub fn draw(&mut self, state: &mut State) -> Result<()> {
        self.sync_windows(state);
        state.host.cursor.sync(state.cursor.shape(), false);
        state.prepare_present();
        state.nested_software();

        for (window, head) in self.windows.iter_mut().zip(&mut state.host.multi) {
            let output = state
                .outputs
                .iter()
                .find(|output| output.id == head.id)
                .unwrap();
            window.resize(output.canvas, output.hdr, head);
            super::shared::place_transform(
                &window.surface,
                &mut window.transform,
                output.transform,
            );
        }

        state.compose();
        state.dma_release.submit();
        state.finish_dma_release();
        let q = self.queue.handle();

        for index in 0..self.windows.len() {
            self.windows[index].present(state, index, &self.shm, &q, self.pq.as_ref())?;
        }

        self.conn.flush()?;

        Ok(())
    }
}

impl Window {
    fn free_slots(&mut self) {
        if let Some(slots) = self.slots.take() {
            for slot in slots {
                slot.buffer.destroy();
            }
        }
    }

    fn resize(&mut self, area: Rect, hdr: bool, head: &mut HeadEvents) {
        if area == self.area && hdr == self.hdr {
            return;
        }

        if (area.w, area.h) != (self.area.w, self.area.h) || hdr != self.hdr {
            self.free_slots();
            head.busy = [false; 2];
            head.generation += 1;
        }

        self.area = area;
        self.hdr = hdr;
        head.area = area;
        head.damage = Damage::full(area.w, area.h);
    }

    fn present(
        &mut self,
        state: &mut State,
        index: usize,
        shm: &wl_shm::WlShm,
        queue: &QueueHandle<State>,
        pq: Option<&color::Pq>,
    ) -> Result<()> {
        let head = &state.host.multi[index];

        if !head.configured || head.paced {
            return Ok(());
        }

        let output = head.id;
        let mut sequence = 0;

        if !head.damage.is_empty() {
            let Some(slot) = head.busy.iter().position(|busy| !busy) else {
                return Ok(());
            };

            self.attach(state, shm, queue, slot, head)?;

            if self.hdr != self.tagged_hdr
                && let Some((pq, surface)) = pq.zip(self.color.as_ref())
            {
                pq.apply(surface, self.hdr);
                self.tagged_hdr = self.hdr;
            }

            state.host.multi[index].damage.clear();
            state.host.multi[index].busy[slot] = true;
            state.seq += 1;
            sequence = state.seq;
            state.trace.push(Event::Number("frame", sequence));
        }

        if sequence != 0 || state.head_pending(output) {
            state.submit_head(output, self.token);
            self.surface.frame(queue, (self.token, sequence));
            self.surface.commit();
            state.host.multi[index].paced = true;
        }

        Ok(())
    }
}
