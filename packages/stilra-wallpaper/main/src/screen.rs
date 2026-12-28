//! Per-output state: layer surface, buffers, playlist and transition progress.

mod publication;
use publication::publish;

use crate::{Result, State, options::Settings, prepare::Shown};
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
/// an empty vec between transitions when stashed off-heap or not needed by an animation.
#[derive(Default)]
pub struct Screen {
    /// Bumped on reset so stale worker results and frame callbacks are ignored.
    pub generation: u64,
    pub settings: Option<Settings>,
    /// Owned by the image worker while `working`.
    pub playlist: Option<Playlist>,
    pub current: Option<Vec<u32>>,
    /// The next image job restores the shown pixels as the transition's old image.
    pub reload: bool,

    /// Prepared pixels waiting for the next paint.
    pub next: Option<Vec<u32>>,
    pub next_preview: Option<Preview>,
    /// `next` came without a preview: blur it once it is on screen.
    pub preview_later: bool,
    presented: Option<Presented>,
    /// The image worker holds a job for this screen.
    pub working: bool,
    /// File on screen, used to resume after a reset and at the next session start.
    pub shown: Option<std::path::PathBuf>,
    /// The monitor's name for remembered and published pictures.
    pub output: String,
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
        self.preview_later = false;
        self.presented = None;
        self.transition = Transition::default();
        self.working = false;
    }
}

impl Screen {
    /// No picture is shown, prepared or requested yet.
    pub fn needs_first(&self) -> bool {
        self.current.is_none() && self.next.is_none() && !self.working
    }

    /// Whether the screen needs its next image prepared now.
    pub fn needs_job(&self, now: u64, prefetch_at: u64, interval: u64) -> bool {
        if self.working || self.next.is_some() {
            return false;
        }

        let rotates = interval > 0 && self.playlist.as_ref().is_some_and(Playlist::multiple);
        let prefetch_due = !self.transition.running() && now >= prefetch_at && rotates;

        self.current.is_none() || prefetch_due
    }

    /// When the screen next needs attention, if a timer is required.
    pub fn wake_time(&self, now: u64, prefetch_at: u64, interval: u64) -> Option<u64> {
        let wake = if self.next.is_none() && !self.working {
            prefetch_at
        } else {
            self.deadline
        };

        let active = self.next.is_some()
            || self.working
            || self.playlist.as_ref().is_some_and(Playlist::multiple);
        let idle = self.current.is_some() && !self.transition.running();

        (idle && wake > now && interval > 0 && active).then_some(wake)
    }

    /// Let the lock screen use the blur of the picture on screen.
    pub fn present_preview(&mut self, preview: Option<Preview>) {
        self.presented = preview.and_then(Preview::present);
    }

    /// Draw the next frame of the transition from `current` to `next`. Returns a picture that
    /// is now shown but still needs its preview.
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
    ) -> Result<Option<Shown>> {
        let size = view.size();
        let width = size.width as usize;
        let settings = self.settings.as_ref().expect("callers set them first");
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
            publish(&self.output, None, (1, 1), || vec![settings.color]);
            self.finish_transition(now, effect, duration, interval);
            return Ok(None);
        }
        let Some(new) = self.next.as_deref() else {
            return Ok(None);
        };
        let slide = Slide {
            old: self.current.as_deref().filter(|pixels| !pixels.is_empty()),
            new,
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
            let size = (width, size.height as usize);
            let preview_later = std::mem::take(&mut self.preview_later);
            let unused = self.finish_transition(now, effect, duration, interval);
            let pixels =
                || unused.unwrap_or_else(|| self.current.clone().expect("presented pixels"));

            if preview_later || self.reload {
                let pixels = pixels();
                publish(&self.output, self.shown.as_deref(), size, || pixels.clone());
                return Ok(Some(Shown {
                    size,
                    pixels,
                    preview: preview_later,
                    stash: self.reload,
                }));
            }

            publish(&self.output, self.shown.as_deref(), size, pixels);
        }

        Ok(None)
    }

    /// The new image is fully shown: promote it and schedule the next change.
    /// Returns the finished pixels when not retained in `self.current`, avoiding a clone.
    fn finish_transition(
        &mut self,
        now: u64,
        effect: Effect,
        duration: u64,
        interval: u64,
    ) -> Option<Vec<u32>> {
        let preview = self.next_preview.take();
        self.present_preview(preview);
        self.shown = self.playlist.as_ref().and_then(|list| list.last.clone());
        let next = self.next.take().unwrap_or_default();
        self.deadline = now.saturating_add(interval);

        let rotates = self.playlist.as_ref().is_some_and(Playlist::multiple);
        let lead = self.prefetch_lead.max(crate::MIN_PREFETCH_LEAD_NS);

        if effect == Effect::None || duration == 0 || interval == 0 || !rotates {
            self.reload = false;
            self.current = Some(Vec::new());
            Some(next)
        } else if interval > lead {
            // Drop the decoded raster from heap while idle; the worker stashes it off-heap
            // and restores it when prefetching the next transition.
            self.reload = true;
            self.current = Some(Vec::new());
            Some(next)
        } else {
            self.reload = false;
            self.current = Some(next);
            None
        }
    }
}

#[cfg(test)]
mod tests;
