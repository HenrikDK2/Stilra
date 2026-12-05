//! Per-output state: layer surface, buffers, playlist and transition progress.

use crate::options::Settings;
use crate::{Result, State};
use stilra_image::{
    Playlist,
    transition::{Effect, Slide, Transition},
};

use stilra_wlclient::{
    BufferedSurface, LayerSurface, OutputId, Scale, Scaling, Size, SurfaceDamage, SurfaceScale,
    layer::{Anchor, Layer, ZwlrLayerShellV1},
    wayland_client::{
        QueueHandle,
        protocol::{wl_compositor::WlCompositor, wl_output::WlOutput, wl_shm::WlShm},
    },
};

/// Namespace reported to the compositor for the layer surface.
const LAYER_NAMESPACE: &str = "wallpaper";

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
    target: Option<BufferedSurface<Option<usize>>>,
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
    /// Monotonic time of the next image change, in nanoseconds.
    pub deadline: u64,
    /// How long before the deadline to start preparing the next image.
    pub prefetch_lead: u64,
    pub transition: Transition,
}

impl Screen {
    pub fn new(output_scale: Scale) -> Self {
        Self {
            layer: None,
            scale: output_scale,
            output_scale,
            target: None,
            logical: Size::default(),
            generation: 0,
            settings: None,
            playlist: None,
            current: None,
            next: None,
            working: false,
            shown: None,
            deadline: 0,
            prefetch_lead: 0,
            transition: Transition::default(),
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
        self.target = Some(BufferedSurface::builder().scale(surface_scale).build());
        self.layer = Some(layer);
    }

    /// The output's integer scale: used until the compositor prefers a fractional one.
    pub fn set_output_scale(&mut self, scale: Scale) {
        self.output_scale = scale;

        if let Some(target) = &self.target {
            target.set_fallback(scale);
        }

        self.sync_scale();
    }

    /// Adopts the surface's current scale; a change starts over at the new size.
    pub fn sync_scale(&mut self) {
        let scale = self
            .target
            .as_ref()
            .map_or(self.output_scale, BufferedSurface::scale);

        if scale != self.scale {
            self.scale = scale;
            self.reset();
        }
    }

    /// Buffer size of the surface at the current scale.
    fn physical(&self) -> Size {
        match &self.target {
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
        self.transition = Transition::default();
        self.working = false;

        if let Some(target) = &mut self.target {
            target.reset();
        }
    }

    /// Size in buffer pixels, or `None` before the first configure.
    pub fn size(&self) -> Option<(usize, usize)> {
        if self.logical.is_empty() {
            return None;
        }

        let size = self.physical();

        Some((size.width as usize, size.height as usize))
    }

    pub fn ready(&self) -> bool {
        self.target.as_ref().is_some_and(BufferedSurface::ready)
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
        let surface = self.layer.as_ref().unwrap().surface();
        let target = self.target.as_mut().unwrap();
        let Some(mut lease) = target.acquire(surface, self.logical, shm, queue)? else {
            return Ok(());
        };

        let size = lease.size();
        let width = size.width as usize;
        let settings = self.settings.as_ref().unwrap();
        let (effect, duration, interval) = (settings.effect, settings.duration, settings.interval);
        let slide = Slide {
            old: self.current.as_deref(),
            new: self.next.as_ref().unwrap(),
            width,
            effect,
            duration_ns: duration,
        };

        let damage = self.transition.paint(lease.pixels(), slide, now);

        let damage = if damage.is_empty() {
            SurfaceDamage::None
        } else {
            SurfaceDamage::Buffer {
                x: damage.start as i32,
                y: 0,
                width: damage.len() as i32,
                height: size.height as i32,
            }
        };

        lease.present_with(damage, self.transition.running(), |surface| {
            if measure {
                surface.frame(queue, crate::protocol::MeasureFrame);
            }
        });

        if !self.transition.running() {
            target.free_memory();
            self.finish_transition(now, effect, interval);
        }

        Ok(())
    }

    /// The new image is fully shown: promote it and schedule the next change.
    fn finish_transition(&mut self, now: u64, effect: Effect, interval: u64) {
        self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
        self.current = self.next.take();
        self.deadline = now.saturating_add(interval);

        let rotates = self.playlist.as_ref().is_some_and(Playlist::multiple);

        if effect == Effect::None || interval == 0 || !rotates {
            self.current = Some(Vec::new());
        }
    }
}
