use crate::{
    Content, Result, State,
    buffer::Slot,
    config::Config,
    paint::{Painter, Shapes},
    providers::Demo,
    widgets::{Rail, Rect},
};
use wayland_client::{
    Proxy, QueueHandle,
    protocol::{
        wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_output::WlOutput, wl_shm::WlShm,
        wl_surface::WlSurface,
    },
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
pub struct Screen {
    output: WlOutput,
    pub surface: Option<WlSurface>,
    role: Option<ZwlrLayerSurfaceV1>,
    pub logical: (u32, u32),
    pub scale: i32,
    pub rail: Option<Rail>,
    slots: Vec<Slot>,
    pixels: Vec<u32>,
    dirty: Vec<bool>,
    shapes: Shapes,
}
impl Screen {
    pub fn new(output: WlOutput) -> Self {
        Self {
            output,
            surface: None,
            role: None,
            logical: (0, 0),
            scale: 1,
            rail: None,
            slots: vec![],
            pixels: vec![],
            dirty: vec![],
            shapes: Shapes::default(),
        }
    }
    pub fn create(
        &mut self,
        id: u32,
        c: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        q: &QueueHandle<State>,
    ) {
        let s = c.create_surface(q, ());
        let role =
            shell.get_layer_surface(&s, Some(&self.output), Layer::Top, "panel".into(), q, id);
        role.set_anchor(Anchor::Left | Anchor::Top | Anchor::Bottom);
        role.set_margin(8, 8, 8, 8);
        // The compositor adds the anchored margin to the exclusive distance.
        role.set_exclusive_zone(72);
        if role.version() >= 4 {
            role.set_keyboard_interactivity(KeyboardInteractivity::OnDemand)
        }
        self.surface = Some(s);
        self.role = Some(role);
        self.resize(false);
    }
    pub fn resize(&self, drawer: bool) {
        if let (Some(s), Some(role)) = (&self.surface, &self.role) {
            role.set_size(if drawer { 412 } else { 72 }, 0);
            s.commit()
        }
    }
    pub fn reset(&mut self) {
        self.slots.clear();
        self.shapes = Shapes::default();
        self.rail = None
    }
    pub fn reload(&mut self, next: &Config, old: &Config) {
        if next.dock != old.dock {
            self.reset()
        } else if !self.dirty.is_empty() {
            self.dirty[0] = true
        }
    }
    pub fn release(&mut self, b: &WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.buffer == *b) {
            slot.busy = false
        }
    }
    pub fn invalidate_clock(&mut self) {
        // Clock is the last child of the rail.
        if let Some(clock) = self.dirty.last_mut() {
            *clock = true;
        }
    }

    pub fn interaction(&mut self, focus: bool, index: Option<usize>) {
        let Some(rail) = &mut self.rail else { return };
        let field = if focus {
            &mut rail.focus
        } else {
            &mut rail.hover
        };
        if *field != index {
            for i in [*field, index].into_iter().flatten() {
                self.dirty[i + 1] = true
            }
            *field = index
        }
    }
    pub fn paint(
        &mut self,
        id: u32,
        shm: &WlShm,
        q: &QueueHandle<State>,
        content: &mut Content,
    ) -> Result<()> {
        let (w, h) = self.logical;
        if w == 0 || h == 0 {
            return Ok(());
        }
        let scale = self.scale as usize;
        let width = (w as usize).checked_mul(scale).ok_or("panel too wide")?;
        let height = (h as usize).checked_mul(scale).ok_or("panel too tall")?;
        let len = width
            .checked_mul(height)
            .filter(|n| *n <= i32::MAX as usize / 4)
            .ok_or("panel too large")?;
        if self.rail.is_none() {
            let rail = Rail::new(h as i32, &content.config, &Demo, &Demo, &Demo);
            self.dirty = vec![false; rail.widgets.len() + 1];
            self.dirty[0] = true;
            self.rail = Some(rail);
            self.pixels.resize(len, 0);
        }
        if !self.dirty.iter().any(|d| *d) {
            return Ok(());
        }
        let i = if let Some(i) = self.slots.iter().position(|s| !s.busy) {
            i
        } else if self.slots.len() < 2 {
            self.slots.push(Slot::new(width, height, id, shm, q)?);
            self.slots.len() - 1
        } else {
            return Ok(());
        };
        let start = content.measure.then(std::time::Instant::now);
        let rail = self.rail.as_ref().unwrap();
        let bounds = |i: usize| {
            if i == 0 {
                return Rect::new(0, 0, w as i32, h as i32);
            }
            let r = rail.widgets[i - 1].rect.inset(-4);
            Rect::new(
                r.x.max(0),
                r.y.max(0),
                (r.x + r.w).min(w as i32) - r.x.max(0),
                (r.y + r.h).min(h as i32) - r.y.max(0),
            )
        };
        let rows = |r: Rect| {
            let s = scale;
            (r.y as usize * s..(r.y + r.h) as usize * s).map(move |y| {
                let start = y * width + r.x as usize * s;
                start..start + r.w as usize * s
            })
        };
        let s = self.surface.as_ref().unwrap();
        for (index, dirty) in self.dirty.iter().enumerate() {
            if !dirty {
                continue;
            }
            let r = bounds(index);
            for row in rows(r) {
                self.pixels[row].fill(0)
            }
            Painter::new(
                &mut self.pixels,
                w as i32,
                h as i32,
                self.scale,
                r,
                &mut self.shapes,
            )
            .rail(rail, content);
            s.damage(r.x, r.y, r.w, r.h);
            for slot in &mut self.slots {
                if slot.stale.is_empty() {
                    slot.stale = vec![false; self.dirty.len()];
                    slot.stale[0] = true
                }
                slot.stale[index] = true
            }
            if index == 0 {
                break;
            }
        }
        let slot = &mut self.slots[i];
        for (j, stale) in slot.stale.iter().enumerate() {
            if *stale {
                for row in rows(bounds(j)) {
                    slot.memory.copy_pixels(row.start, &self.pixels[row])
                }
                if j == 0 {
                    break;
                }
            }
        }
        slot.stale.fill(false);
        if let Some(start) = start {
            s.frame(q, ());
            if !self.dirty[0] {
                eprintln!(
                    "widget-redraw {} {}",
                    self.dirty.iter().filter(|d| **d).count(),
                    start.elapsed().as_nanos()
                );
            }
        }
        self.dirty.fill(false);
        slot.busy = true;
        if s.version() >= 3 {
            s.set_buffer_scale(self.scale)
        }
        s.attach(Some(&slot.buffer), 0, 0);
        s.commit();
        Ok(())
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        if let Some(role) = self.role.take() {
            role.destroy();
        }
        if let Some(s) = self.surface.take() {
            s.destroy();
        }
        if self.output.version() >= 3 {
            self.output.release();
        }
    }
}
