//! Per-output state: layer surface, buffers, playlist and transition progress.

use crate::damage::Damage;
use crate::options::{Effect, Settings};
use crate::paint::{self, Frame, Progress};
use crate::{Result, State, playlist::Playlist};

use stilra_wlclient::{
    FrameClock, LayerSurface, OutputId, Scale, Scaling, Size, SlotRing, SurfaceScale,
    layer::{Anchor, Layer, ZwlrLayerShellV1},
    wayland_client::{
        Proxy, QueueHandle,
        protocol::{
            wl_compositor::WlCompositor,
            wl_output::WlOutput,
            wl_shm::{Format, WlShm},
            wl_surface::WlSurface,
        },
    },
};

/// Namespace reported to the compositor for the layer surface.
const LAYER_NAMESPACE: &str = "wallpaper";

/// Surface version that has `set_buffer_scale`.
const SURFACE_VERSION_BUFFER_SCALE: u32 = 3;

/// Surface version that has `damage_buffer`.
const SURFACE_VERSION_DAMAGE_BUFFER: u32 = 4;

/// Everything drawn on one output.
///
/// `current` holds the pixels on screen: `None` before the first paint, and
/// an empty vec when nothing more will transition from it.
pub struct Screen {
    pub layer: Option<LayerSurface>,
    /// Output scale the buffers are drawn for; set on reset.
    pub scale: Scale,
    /// Integer scale of the output: the scale until the compositor prefers a fractional one.
    pub output_scale: Scale,
    surface_scale: Option<SurfaceScale>,
    /// Size in logical pixels from the last configure; zero until configured.
    pub logical: Size,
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
    /// Paces transition frames; ready when the compositor showed the last one.
    pub clock: FrameClock,
    /// Monotonic time of the next image change, in nanoseconds.
    pub deadline: u64,
    /// How long before the deadline to start preparing the next image.
    pub prefetch_lead: u64,
    /// Monotonic time the running transition began.
    pub started: Option<u64>,
    ring: SlotRing<Option<usize>>,
    /// Both images are single-color rows, so rows paint as stripes.
    flat_rows: bool,
    /// Edge reached by the last transition frame.
    edge: usize,
}

impl Screen {
    pub fn new(output_scale: Scale) -> Self {
        Self {
            layer: None,
            scale: output_scale,
            output_scale,
            surface_scale: None,
            logical: Size::default(),
            generation: 0,
            settings: None,
            playlist: None,
            current: None,
            next: None,
            working: false,
            shown: None,
            clock: FrameClock::new(),
            deadline: 0,
            prefetch_lead: 0,
            started: None,
            ring: SlotRing::new(Format::Xrgb8888),
            flat_rows: false,
            edge: 0,
        }
    }

    /// Create the background layer surface on `output`.
    pub fn create(
        &mut self,
        id: OutputId,
        output: &WlOutput,
        (compositor, shell, scaling): (&WlCompositor, &ZwlrLayerShellV1, &Scaling),
        queue: &QueueHandle<State>,
    ) {
        let layer = LayerSurface::builder(Layer::Background)
            .namespace(LAYER_NAMESPACE)
            .output(output)
            .anchor(Anchor::all())
            .exclusive_zone(-1)
            .input_passthrough()
            .build(compositor, shell, queue, id);
        let surface_scale = SurfaceScale::new(scaling, layer.surface(), queue, id);
        surface_scale.set_fallback(self.output_scale);

        self.scale = surface_scale.scale();
        self.surface_scale = Some(surface_scale);
        self.layer = Some(layer);
    }

    /// The output's integer scale: used until the compositor prefers a fractional one.
    pub fn set_output_scale(&mut self, scale: Scale) {
        self.output_scale = scale;

        if let Some(surface_scale) = &self.surface_scale {
            surface_scale.set_fallback(scale);
        }

        self.sync_scale();
    }

    /// Adopts the surface's current scale; a change starts over at the new size.
    pub fn sync_scale(&mut self) {
        let scale = self
            .surface_scale
            .as_ref()
            .map_or(self.output_scale, SurfaceScale::scale);

        if scale != self.scale {
            self.scale = scale;
            self.reset();
        }
    }

    /// Buffer size of the surface at the current scale.
    fn physical(&self) -> Size {
        match &self.surface_scale {
            Some(scale) => scale.physical(self.logical),
            None => self.logical.scaled(self.scale.ceil() as u32),
        }
    }

    /// Forget everything derived from the old output state.
    pub fn reset(&mut self) {
        self.generation += 1;
        self.settings = None;
        self.playlist = None;
        self.current = None;
        self.next = None;
        self.ring.clear();
        self.started = None;
        self.working = false;
        self.clock.reset();
    }

    /// Size in buffer pixels, or `None` before the first configure.
    pub fn size(&self) -> Option<(usize, usize)> {
        if self.logical.is_empty() {
            return None;
        }

        let size = self.physical();

        Some((size.width as usize, size.height as usize))
    }

    /// Draw the next frame of the transition from `current` to `next`.
    ///
    /// Requires `settings`, `layer` and `next`. Does nothing while both
    /// buffers are held by the compositor.
    pub fn paint(
        &mut self,
        shm: &WlShm,
        queue: &QueueHandle<State>,
        now: u64,
        measure: bool,
    ) -> Result<()> {
        let (width, height) = self.size().ok_or("missing output dimensions")?;
        let buffer_size = Size::new(width as u32, height as u32);
        let Some(slot) = self.ring.acquire(shm, queue, buffer_size)? else {
            return Ok(());
        };

        let surface = self.layer.as_ref().unwrap().surface().clone();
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

        let damage = paint::draw(slot, &frame);

        match &self.surface_scale {
            Some(scale) => scale.place(&surface, self.logical),
            None if surface.version() >= SURFACE_VERSION_BUFFER_SCALE => {
                surface.set_buffer_scale(self.scale.ceil());
            }
            None => (),
        }

        slot.attach(&surface);
        self.report_damage(&surface, damage, height);
        self.edge = progress.edge;

        if progress.finished {
            self.finish_transition(now, effect, interval);
        } else {
            self.started.get_or_insert(now);
            self.clock.request(&surface, queue);
        }

        if measure {
            surface.frame(queue, crate::protocol::MeasureFrame);
        }

        surface.commit();

        Ok(())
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

        let logical_left = (self.scale.logical_ceil(left as i32) - 1).max(0) as usize;
        let logical_right = self.scale.logical_ceil(right as i32) as usize;
        surface.damage(
            logical_left as i32,
            0,
            (logical_right - logical_left) as i32,
            self.logical.height as i32,
        );
    }

    /// The new image is fully shown: promote it and schedule the next change.
    fn finish_transition(&mut self, now: u64, effect: Effect, interval: u64) {
        // Peers may retain the final wl_buffer until the next image arrives.
        self.ring.free_memory();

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
