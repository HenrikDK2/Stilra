//! Per-output state: layer surface, buffers, playlist and transition progress.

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
    /// `next` came without a preview: blur it once it is on screen.
    pub preview_later: bool,
    presented: Option<Presented>,
    /// The image worker holds a job for this screen.
    pub working: bool,
    /// File on screen, used to resume after a reset and at the next session start.
    pub shown: Option<std::path::PathBuf>,
    /// Output name; the login screen shows the frame published under it.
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
            publish(&self.output, None, (1, 1), vec![settings.color]);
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
            let shown = self.playlist.as_ref().and_then(|list| list.last.clone());
            let size = (width, size.height as usize);
            let preview_later = std::mem::take(&mut self.preview_later);
            let mut unused = self.finish_transition(now, effect, duration, interval);

            if preview_later && let Some(pixels) = unused.take() {
                return Ok(Some(Shown {
                    path: shown,
                    size,
                    pixels,
                }));
            }

            let socket = stilra_image::published::socket();
            let should_send = stilra_image::published::valid_name(&self.output) && socket.exists();

            if shown.is_some() || should_send {
                let pixels = unused.unwrap_or_else(|| {
                    if should_send {
                        self.current.clone().unwrap_or_default()
                    } else {
                        Vec::new()
                    }
                });
                publish(&self.output, shown, size, pixels);
            }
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

        if effect == Effect::None || duration == 0 || interval == 0 || !rotates {
            self.current = Some(Vec::new());
            Some(next)
        } else if interval > crate::MIN_PREFETCH_LEAD_NS {
            // No copy stays: the next job decodes the shown file again.
            self.reload = true;
            self.current = Some(Vec::new());
            Some(next)
        } else {
            self.current = Some(next);
            None
        }
    }
}

/// Remember the file on screen and hand the finished frame to the login screen's backdrop
/// service, off the main thread. Skipped where no service runs.
pub fn publish(
    output: &str,
    shown: Option<std::path::PathBuf>,
    size: (usize, usize),
    pixels: Vec<u32>,
) {
    let socket = stilra_image::published::socket();
    let publish = stilra_image::published::valid_name(output) && socket.exists();

    if shown.is_none() && !publish {
        return;
    }

    let output = output.to_owned();
    let work = move || {
        if let Some(shown) = shown
            && let Err(error) = stilra_image::shown::remember(&output, &shown)
        {
            stilra_log::warn!("app", "wallpaper: remember shown: {error}");
        }

        let (width, height) = size;
        let image = stilra_image::Image {
            width,
            height,
            pixels,
        };

        if publish && let Err(error) = stilra_image::published::publish(&socket, &output, &image) {
            stilra_log::warn!("app", "wallpaper: publish backdrop: {error}");
        }
    };

    if let Err(error) = std::thread::Builder::new()
        .name("wallpaper-publish".into())
        .spawn(work)
    {
        stilra_log::warn!("app", "wallpaper: publish backdrop: {error}");
    }
}
