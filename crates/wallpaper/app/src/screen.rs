use crate::buffer::Slot;
use crate::{
    Result, State,
    options::{Effect, Settings},
    playlist::Playlist,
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
    pub output: WlOutput,
    pub surface: Option<WlSurface>,
    pub role: Option<ZwlrLayerSurfaceV1>,
    pub name: String,
    pub scale: i32,
    pub logical: (u32, u32),
    pub generation: u64,
    pub settings: Option<Settings>,
    pub playlist: Option<Playlist>,
    pub current: Option<Vec<u32>>,
    pub next: Option<Vec<u32>>,
    pub working: bool,
    pub shown: Option<std::path::PathBuf>,
    pub frame_ready: bool,
    pub deadline: u64,
    pub prefetch_lead: u64,
    pub started: Option<u64>,
    slots: Vec<Slot>,
    flat_rows: bool,
    edge: usize,
}

impl Screen {
    pub fn new(output: WlOutput) -> Self {
        Self {
            output,
            surface: None,
            role: None,
            name: String::new(),
            scale: 1,
            logical: (0, 0),
            generation: 0,
            settings: None,
            playlist: None,
            current: None,
            next: None,
            working: false,
            shown: None,
            frame_ready: true,
            deadline: 0,
            prefetch_lead: 0,
            started: None,
            slots: vec![],
            flat_rows: false,
            edge: 0,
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
        let role = shell.get_layer_surface(
            &s,
            Some(&self.output),
            Layer::Background,
            "wallpaper".into(),
            q,
            id,
        );
        role.set_size(0, 0);
        role.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        role.set_exclusive_zone(-1);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);
        let empty = c.create_region(q, ());
        s.set_input_region(Some(&empty));
        empty.destroy();
        s.commit();
        self.surface = Some(s);
        self.role = Some(role);
    }

    pub fn reset(&mut self) {
        self.generation += 1;
        self.settings = None;
        self.playlist = None;
        self.current = None;
        self.next = None;
        self.slots.clear();
        self.started = None;
        self.working = false;
        self.frame_ready = true;
    }

    pub fn size(&self) -> Option<(usize, usize)> {
        (self.logical.0 != 0 && self.logical.1 != 0).then(|| {
            (
                self.logical.0 as usize * self.scale as usize,
                self.logical.1 as usize * self.scale as usize,
            )
        })
    }

    pub fn release(&mut self, buf: &WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|s| s.buffer == *buf) {
            slot.busy = false;
        }
        self.slots.retain(|slot| slot.busy || slot.memory.is_some());
    }

    #[expect(
        clippy::too_many_lines,
        reason = "quality backlog: extract named steps"
    )]
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    #[expect(
        clippy::excessive_nesting,
        reason = "quality backlog: flatten nested branches"
    )]
    pub fn paint(&mut self, id: u32, shm: &WlShm, q: &QueueHandle<State>, now: u64) -> Result<()> {
        let (w, h) = self.size().ok_or("missing output dimensions")?;
        let i = if let Some(i) = self.slots.iter().position(|s| !s.busy) {
            i
        } else if self.slots.len() < 2 {
            self.slots.push(Slot::new(w, h, id, shm, q)?);
            self.slots.len() - 1
        } else {
            return Ok(());
        };
        let s = self.surface.as_ref().unwrap();
        let settings = self.settings.as_ref().unwrap();
        let new = self.next.as_ref().unwrap();
        let slot = &mut self.slots[i];
        let old = self.current.as_deref();
        let elapsed = if old.is_some() && settings.effect != Effect::None {
            now - self.started.unwrap_or(now)
        } else {
            settings.duration
        };
        let finished = elapsed >= settings.duration;
        let edge = if finished {
            w
        } else {
            (u128::from(elapsed) * w as u128 / u128::from(settings.duration)) as usize
        };
        let alpha = if finished {
            256
        } else {
            (u128::from(elapsed) * 256 / u128::from(settings.duration)) as u32
        };
        let previous_edge = self.started.map_or(0, |_| self.edge);
        let dst = slot.memory.as_mut().expect("released slot has a mapping");
        let mut damage = (0, w);
        if let Some(old) = old
            && matches!(settings.effect, Effect::Slide | Effect::Fade)
            && self.started.is_none()
        {
            self.flat_rows = [old, new]
                .iter()
                .all(|image| image.chunks_exact(w).all(|row| row[1..] == row[..w - 1]));
        }
        match (settings.effect, old) {
            (Effect::Wipe | Effect::Slide, Some(old)) => {
                let slide = settings.effect == Effect::Slide;
                damage = if slide { (w, 0) } else { (previous_edge, edge) };
                for (y, (old, new)) in old.chunks_exact(w).zip(new.chunks_exact(w)).enumerate() {
                    if slide && !self.flat_rows {
                        dst.copy_pixels(y * w, &old[edge..]);
                        dst.copy_pixels(y * w + w - edge, &new[..edge]);
                        if damage != (0, w) {
                            crate::buffer::slide_damage(old, new, previous_edge, edge, &mut damage);
                        }
                    } else {
                        if slot.edge.is_none() {
                            dst.copy_pixels(y * w, old);
                        }
                        if slide {
                            if old[0] == new[0] {
                                continue;
                            }
                            damage = (w - edge, w - previous_edge);
                        }
                        let from = slot.edge.unwrap_or(0);
                        let strip = if slide {
                            w - edge..w - from
                        } else {
                            from..edge
                        };
                        dst.copy_pixels(y * w + strip.start, &new[strip]);
                    }
                }
                slot.edge = Some(edge);
            }
            (Effect::Fade, Some(old)) if !finished => {
                if self.flat_rows {
                    dst.fade_stripes(old, new, alpha, w);
                } else {
                    dst.fade(old, new, alpha);
                }
            }
            _ => dst.copy_pixels(0, new),
        }
        if s.version() >= 3 {
            s.set_buffer_scale(self.scale);
        }
        s.attach(Some(&slot.buffer), 0, 0);
        let (left, right) = damage;
        if left < right {
            if s.version() >= 4 {
                s.damage_buffer(left as i32, 0, (right - left) as i32, h as i32);
            } else {
                let scale = self.scale as usize;
                s.damage(
                    (left / scale) as i32,
                    0,
                    (right.div_ceil(scale) - left / scale) as i32,
                    self.logical.1 as i32,
                );
            }
        }
        self.edge = edge;
        slot.busy = true;
        if finished {
            // Peers may retain the final wl_buffer until the next image arrives.
            self.slots.retain_mut(|slot| {
                slot.memory = None;
                slot.busy
            });
            self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
            self.current = self.next.take();
            self.started = None;
            self.deadline = now.saturating_add(settings.interval);
            if settings.effect == Effect::None
                || settings.interval == 0
                || !self.playlist.as_ref().is_some_and(Playlist::multiple)
            {
                self.current = Some(Vec::new());
            }
        } else {
            self.started.get_or_insert(now);
            self.frame_ready = false;
            s.frame(q, (id, self.generation));
        }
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
