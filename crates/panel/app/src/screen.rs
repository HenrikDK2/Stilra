use crate::{
    Content, Result, State,
    buffer::Slot,
    config::Config,
    damage,
    paint::{Painter, Shapes},
    widgets::Rail,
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
    blur: Option<crate::blur::Effect>,
    pub drawer: Option<panel_protocol::panel::wm_panel_v1::Origin>,
    output: WlOutput,
    pub surface: Option<WlSurface>,
    role: Option<ZwlrLayerSurfaceV1>,
    pub logical: (u32, u32),
    pub scale: i32,
    pub rail: Option<Rail>,
    slots: Vec<Slot>,
    pixels: Vec<u32>,
    pub dirty: Vec<bool>,
    shapes: Shapes,
}

impl Screen {
    pub fn new(output: WlOutput) -> Self {
        Self {
            blur: None,
            drawer: None,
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
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        queue: &QueueHandle<State>,
    ) {
        let surface = compositor.create_surface(queue, ());
        let role = shell.get_layer_surface(
            &surface,
            Some(&self.output),
            Layer::Top,
            "panel".into(),
            queue,
            id,
        );
        role.set_anchor(Anchor::Left | Anchor::Top | Anchor::Bottom);
        role.set_margin(8, 8, 8, 8);
        // The compositor adds the anchored margin to the exclusive distance.
        role.set_exclusive_zone(72);

        if role.version() >= 4 {
            role.set_keyboard_interactivity(KeyboardInteractivity::OnDemand)
        }

        self.surface = Some(surface);
        self.role = Some(role);
        self.resize(false);
    }

    pub fn resize(&self, drawer: bool) {
        if let (Some(surface), Some(role)) = (&self.surface, &self.role) {
            role.set_size(if drawer { 412 } else { 72 }, 0);
            surface.commit()
        }
    }

    /// Keeps the blur region on the glass; the next paint commits it.
    pub fn sync_blur(
        &mut self,
        blur: &crate::blur::Blur,
        compositor: &WlCompositor,
        queue: &QueueHandle<State>,
    ) {
        let Some(surface) = &self.surface else { return };

        if self.logical.1 != 0
            && blur.sync(&mut self.blur, surface, compositor, self.logical.1, queue)
            && let Some(dirty) = self.dirty.first_mut()
        {
            *dirty = true;
        }
    }

    pub fn set_drawer(&mut self, origin: Option<panel_protocol::panel::wm_panel_v1::Origin>) {
        if self.drawer == origin {
            return;
        }

        let resize = self.drawer.is_some() != origin.is_some();
        self.drawer = origin;

        if resize {
            if origin.is_none()
                && let Some(role) = &self.role
                && role.version() >= 4
            {
                role.set_keyboard_interactivity(KeyboardInteractivity::None);
            }

            self.resize(origin.is_some());
        } else if let Some(calendar) = self.dirty.last_mut() {
            *calendar = true;
        }
    }

    pub fn reset(&mut self) {
        self.slots.clear();
        self.shapes = Shapes::default();

        self.rail = None
    }

    pub fn reload(&mut self, next: &Config, old: &Config) {
        if next.dock != old.dock {
            self.reset();
            return;
        }

        let Some(rail) = &self.rail else { return };

        if self.drawer.is_some() && (next.iso != old.iso || next.theme != old.theme) {
            self.dirty[rail.widgets.len() + 1] = true;
        }

        let background = |theme: &crate::theme::Theme| {
            (
                theme.shadow,
                theme.glass,
                theme.border,
                theme.highlight,
                theme.card,
                theme.separator,
            )
        };

        if background(&next.theme) != background(&old.theme)
            || next.font != old.font
            || next.mono != old.mono
        {
            self.dirty[0] = true;
            return;
        }

        for (index, widget) in rail.widgets.iter().enumerate() {
            self.dirty[index + 1] |= widget.colors(&old.theme) != widget.colors(&next.theme)
                || rail.hover == Some(index) && old.theme.hover != next.theme.hover
                || rail.focus == Some(index) && old.theme.focus != next.theme.focus;
        }

        if old.clock12 != next.clock12 {
            self.invalidate_clock();
        }
    }

    pub fn release(&mut self, buffer: &WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.buffer == *buffer) {
            slot.busy = false
        }
    }

    pub fn invalidate_clock(&mut self) {
        if let Some(rail) = &self.rail {
            self.dirty[rail.widgets.len()] = true;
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
        queue: &QueueHandle<State>,
        content: &mut Content,
        desktop: &crate::desktop::Desktop,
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
            let rail = Rail::new(
                h as i32,
                &content.config,
                desktop,
                desktop,
                &content.services,
            );
            self.dirty = vec![false; rail.widgets.len() + 2];
            self.dirty[0] = true;
            self.rail = Some(rail);
            self.pixels.resize(len, 0);
        }

        if !self.dirty.iter().any(|d| *d) {
            return Ok(());
        }

        let i = if let Some(i) = self.slots.iter().position(|slot| !slot.busy) {
            i
        } else if self.slots.len() < 2 {
            self.slots.push(Slot::new(width, height, id, shm, queue)?);
            self.slots.len() - 1
        } else {
            return Ok(());
        };
        let start = content.measure.then(std::time::Instant::now);
        let rail = self.rail.as_ref().unwrap();
        let bounds = |index| {
            if index == rail.widgets.len() + 1 {
                let top = crate::paint::drawer::calendar_bounds(
                    h as i32,
                    panel_protocol::panel::wm_panel_v1::Origin::Clock,
                )
                .y
                .max(0);
                crate::widgets::Rect::new(80, top, (w as i32 - 80).max(0), h as i32 - top)
            } else {
                damage::bounds(index, rail, w as i32, h as i32)
            }
        };

        let rows = |rect| damage::rows(rect, scale, width);

        let surface = self.surface.as_ref().unwrap();

        for (index, dirty) in self.dirty.iter().enumerate() {
            if !dirty {
                continue;
            }

            let rect = bounds(index);

            for row in rows(rect) {
                self.pixels[row].fill(0)
            }

            let mut painter = Painter::new(
                &mut self.pixels,
                w as i32,
                h as i32,
                self.scale,
                rect,
                &mut self.shapes,
            );
            painter.rail(rail, content);

            if let Some(origin) = self.drawer {
                painter.calendar(content, origin);
            }

            surface.damage(rect.x, rect.y, rect.w, rect.h);

            // Each buffer accumulates changes while the compositor owns it.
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

        let backing_bytes = (self.pixels.capacity() + len * self.slots.len()) * size_of::<u32>();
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
            surface.frame(queue, ());

            if !self.dirty[0] {
                eprintln!(
                    "widget-redraw {} {} {backing_bytes}",
                    self.dirty.iter().filter(|d| **d).count(),
                    start.elapsed().as_nanos()
                );
            }
        }

        self.dirty.fill(false);
        slot.busy = true;

        if surface.version() >= 3 {
            surface.set_buffer_scale(self.scale)
        }

        surface.attach(Some(&slot.buffer), 0, 0);
        surface.commit();
        Ok(())
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        if let Some(role) = self.role.take() {
            role.destroy();
        }

        if let Some(surface) = self.surface.take() {
            surface.destroy();
        }

        if self.output.version() >= 3 {
            self.output.release();
        }
    }
}
