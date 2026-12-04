//! Per-output state: layer surface, buffers, playlist and transition progress.

use crate::buffer::Slot;
use crate::damage::Damage;
use crate::options::{Effect, Settings};
use crate::paint::{self, Frame, Progress};
use crate::{Result, State, playlist::Playlist};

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

/// Namespace reported to the compositor for the layer surface.
const LAYER_NAMESPACE: &str = "wallpaper";

/// Buffers per output: one on screen, one being drawn.
const MAX_SLOTS: usize = 2;

/// Surface version that has `set_buffer_scale`.
const SURFACE_VERSION_BUFFER_SCALE: u32 = 3;

/// Surface version that has `damage_buffer`.
const SURFACE_VERSION_DAMAGE_BUFFER: u32 = 4;

/// Output version that has `release`.
const OUTPUT_VERSION_RELEASE: u32 = 3;

/// Everything drawn on one output.
///
/// `current` holds the pixels on screen: `None` before the first paint, and
/// an empty vec when nothing more will transition from it.
pub struct Screen {
    pub output: WlOutput,
    pub surface: Option<WlSurface>,
    pub role: Option<ZwlrLayerSurfaceV1>,
    pub name: String,
    pub scale: i32,
    /// Size in logical pixels from the last configure; zero until configured.
    pub logical: (u32, u32),
    /// Bumped on reset so stale worker results and frame callbacks are ignored.
    pub generation: u64,
    pub settings: Option<Settings>,
    /// Owned by the image worker while `working`.
    pub playlist: Option<Playlist>,
    pub current: Option<Vec<u32>>,
    /// Prepared pixels waiting for the next paint.
    pub next: Option<Vec<u32>>,
    /// The image worker holds a job for this screen.
    pub working: bool,
    /// File on screen, used to resume after a reset.
    pub shown: Option<std::path::PathBuf>,
    /// The compositor answered the last frame callback.
    pub frame_ready: bool,
    /// Monotonic time of the next image change, in nanoseconds.
    pub deadline: u64,
    /// How long before the deadline to start preparing the next image.
    pub prefetch_lead: u64,
    /// Monotonic time the running transition began.
    pub started: Option<u64>,
    slots: Vec<Slot>,
    /// Both images are single-color rows, so rows paint as stripes.
    flat_rows: bool,
    /// Edge reached by the last transition frame.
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
        compositor: &WlCompositor,
        shell: &ZwlrLayerShellV1,
        queue: &QueueHandle<State>,
    ) {
        let surface = compositor.create_surface(queue, ());
        let role = shell.get_layer_surface(
            &surface,
            Some(&self.output),
            Layer::Background,
            LAYER_NAMESPACE.into(),
            queue,
            id,
        );
        role.set_size(0, 0);
        role.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        role.set_exclusive_zone(-1);
        role.set_keyboard_interactivity(KeyboardInteractivity::None);

        // An empty input region lets pointer events fall through.
        let empty = compositor.create_region(queue, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();
        surface.commit();

        self.surface = Some(surface);
        self.role = Some(role);
    }

    /// Forget everything derived from the old output state.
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

    /// Size in buffer pixels, or `None` before the first configure.
    pub fn size(&self) -> Option<(usize, usize)> {
        let (logical_width, logical_height) = self.logical;

        if logical_width == 0 || logical_height == 0 {
            return None;
        }

        let scale = self.scale as usize;

        Some((
            logical_width as usize * scale,
            logical_height as usize * scale,
        ))
    }

    pub fn release(&mut self, buffer: &WlBuffer) {
        if let Some(slot) = self.slots.iter_mut().find(|slot| slot.buffer == *buffer) {
            slot.busy = false;
        }

        self.slots.retain(|slot| slot.busy || slot.memory.is_some());
    }

    /// Draw the next frame of the transition from `current` to `next`.
    ///
    /// Requires `settings`, `surface` and `next`. Does nothing while both
    /// buffers are held by the compositor.
    pub fn paint(
        &mut self,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        now: u64,
    ) -> Result<()> {
        let (width, height) = self.size().ok_or("missing output dimensions")?;
        let Some(slot_index) = self.free_slot(width, height, id, shm, queue)? else {
            return Ok(());
        };

        let surface = self.surface.clone().unwrap();
        let settings = self.settings.as_ref().unwrap();
        let (effect, duration, interval) = (settings.effect, settings.duration, settings.interval);
        let new_pixels = self.next.as_ref().unwrap();
        let old_pixels = self.current.as_deref();

        let elapsed = match old_pixels {
            Some(_) if effect != Effect::None => now - self.started.unwrap_or(now),
            _ => duration,
        };

        let progress = Progress::new(elapsed, duration, width);

        if let Some(old) = old_pixels
            && matches!(effect, Effect::Slide | Effect::Fade)
            && self.started.is_none()
        {
            self.flat_rows = paint::rows_are_flat(old, new_pixels, width);
        }

        let frame = Frame {
            old: old_pixels,
            new: new_pixels,
            width,
            effect,
            progress,
            previous_edge: self.started.map_or(0, |_| self.edge),
            flat_rows: self.flat_rows,
        };

        let slot = &mut self.slots[slot_index];
        let damage = paint::draw(slot, &frame);

        if surface.version() >= SURFACE_VERSION_BUFFER_SCALE {
            surface.set_buffer_scale(self.scale);
        }

        surface.attach(Some(&slot.buffer), 0, 0);
        slot.busy = true;
        self.report_damage(&surface, damage, height);
        self.edge = progress.edge;

        if progress.finished {
            self.finish_transition(now, effect, interval);
        } else {
            self.started.get_or_insert(now);
            self.frame_ready = false;
            surface.frame(queue, (id, self.generation));
        }

        surface.commit();

        Ok(())
    }

    /// Index of a buffer the compositor released, creating one while under the cap.
    fn free_slot(
        &mut self,
        width: usize,
        height: usize,
        id: u32,
        shm: &WlShm,
        queue: &QueueHandle<State>,
    ) -> Result<Option<usize>> {
        if let Some(index) = self.slots.iter().position(|slot| !slot.busy) {
            return Ok(Some(index));
        }

        if self.slots.len() >= MAX_SLOTS {
            return Ok(None);
        }

        self.slots.push(Slot::new(width, height, id, shm, queue)?);

        Ok(Some(self.slots.len() - 1))
    }

    /// Tell the compositor which columns changed, in the units its version supports.
    fn report_damage(&self, surface: &WlSurface, damage: Damage, buffer_height: usize) {
        if damage.is_empty() {
            return;
        }

        let Damage { left, right } = damage;

        if surface.version() >= SURFACE_VERSION_DAMAGE_BUFFER {
            surface.damage_buffer(left as i32, 0, (right - left) as i32, buffer_height as i32);
            return;
        }

        let scale = self.scale as usize;
        let logical_left = left / scale;
        let logical_right = right.div_ceil(scale);
        surface.damage(
            logical_left as i32,
            0,
            (logical_right - logical_left) as i32,
            self.logical.1 as i32,
        );
    }

    /// The new image is fully shown: promote it and schedule the next change.
    fn finish_transition(&mut self, now: u64, effect: Effect, interval: u64) {
        // Peers may retain the final wl_buffer until the next image arrives.
        self.slots.retain_mut(|slot| {
            slot.memory = None;
            slot.busy
        });

        self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
        self.current = self.next.take();
        self.started = None;
        self.deadline = now.saturating_add(interval);

        let rotates = self.playlist.as_ref().is_some_and(Playlist::multiple);

        if effect == Effect::None || interval == 0 || !rotates {
            self.current = Some(Vec::new());
        }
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

        if self.output.version() >= OUTPUT_VERSION_RELEASE {
            self.output.release();
        }
    }
}
