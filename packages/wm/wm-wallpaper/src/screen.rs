//! Per-output state: layer surface, buffers, playlist and transition progress.

use crate::{Result, State, options::Settings};
use stilra_app::{OutputModel, ViewFrame};
use stilra_image::{
    Playlist,
    transition::{Effect, Slide, Transition},
    wallpaper::{Presented, Preview},
};

use stilra_wlclient::{SurfaceDamage, wayland_client::QueueHandle};

/// Everything drawn on one output.
///
/// `current` holds the pixels on screen: `None` before the first paint, and
/// an empty vec between transitions when the raster is packed or no longer needed.
#[derive(Default)]
pub struct Screen {
    /// Bumped on reset so stale worker results and frame callbacks are ignored.
    pub generation: u64,
    pub settings: Option<Settings>,
    /// Owned by the image worker while `working`.
    pub playlist: Option<Playlist>,
    pub current: Option<Vec<u32>>,
    /// The next image job decodes `shown` again as the transition's old image.
    pub reload: bool,
    /// Prepared pixels waiting for the next paint.
    pub next: Option<Vec<u32>>,
    pub next_preview: Option<Preview>,
    presented: Option<Presented>,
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

impl OutputModel for Screen {
    type History = Option<usize>;

    fn reset(&mut self) {
        self.generation += 1;
        self.settings = None;
        self.playlist = None;
        self.current = None;
        self.reload = false;
        self.next = None;
        self.next_preview = None;
        self.presented = None;
        self.transition = Transition::default();
        self.working = false;
    }
}

impl Screen {
    /// Draw the next frame of the transition from `current` to `next`.
    ///
    /// Requires `settings`, `layer` and `next`. Does nothing while both
    /// buffers are held by the compositor.
    pub fn paint(
        &mut self,
        view: &mut ViewFrame<'_, State, Option<usize>>,
        queue: &QueueHandle<State>,
        now: u64,
        measure: bool,
        solids: Option<&crate::WpSinglePixelBufferManagerV1>,
    ) -> Result<()> {
        let size = view.size();
        let width = size.width as usize;
        let settings = self.settings.as_ref().unwrap();
        let (effect, duration, interval) = (settings.effect, settings.duration, settings.interval);
        let before_commit =
            |surface: &stilra_wlclient::wayland_client::protocol::wl_surface::WlSurface| {
                if measure {
                    surface.frame(queue, crate::protocol::MeasureFrame);
                }
            };
        // A missing path and solid mode both make the playlist empty by
        // construction. Keep failed decodes and slideshows on the image path.
        if (settings.path.is_none() || settings.mode == stilra_image::Mode::Solid)
            && let Some(manager) = solids
            && view.present_solid(manager, settings.color, before_commit)
        {
            self.finish_transition(now, effect, duration, interval);
            return Ok(());
        }
        let slide = Slide {
            old: self.current.as_deref().filter(|pixels| !pixels.is_empty()),
            new: self.next.as_ref().unwrap(),
            width,
            effect,
            duration_ns: duration,
        };

        let presented = view.paint(
            |memory, history| {
                let damage = self.transition.paint((memory, history), slide, now);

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

                (damage, self.transition.running())
            },
            before_commit,
        )?;

        if presented && !self.transition.running() {
            view.free_memory();
            self.finish_transition(now, effect, duration, interval);
        }

        Ok(())
    }

    /// The new image is fully shown: promote it and schedule the next change.
    fn finish_transition(&mut self, now: u64, effect: Effect, duration: u64, interval: u64) {
        self.presented = self.next_preview.take().and_then(Preview::present);
        self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
        let next = self.next.take().unwrap();
        self.deadline = now.saturating_add(interval);

        let rotates = self.playlist.as_ref().is_some_and(Playlist::multiple);

        if effect == Effect::None || duration == 0 || interval == 0 || !rotates {
            self.current = Some(Vec::new());
        } else if interval > crate::MIN_PREFETCH_LEAD_NS {
            // No copy stays: the next job decodes the shown file again.
            self.reload = true;
            self.current = Some(Vec::new());
        } else {
            self.current = Some(next);
        }
    }
}
