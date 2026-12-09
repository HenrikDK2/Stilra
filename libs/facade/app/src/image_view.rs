//! Shared image navigation, loading and presentation for embedded and standalone views.

mod motion;
mod paint;
mod read;
mod swipe;

use std::{
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

use stilra_image::Image;
use stilra_sys::{eventfd::EventFd, time::monotonic_ns};

use motion::{Heading, Motion};

pub use motion::{ImageMotion, TransitionStyle};
pub use paint::Layout;
pub use read::{FORMATS, neighbors, supported_path};

struct Frame {
    index: usize,
    image: Image,
}

/// One image sequence and its current view.
///
/// ```no_run
/// # use stilra_app::image_view::{ImageLoader, ImageView};
/// let mut loader = ImageLoader::new()?;
/// let view = ImageView::new(vec!["photo.png".into()], 0, &mut loader);
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ImageView {
    paths: Vec<PathBuf>,
    selected: usize,
    request: Option<(u64, usize)>,
    base: Option<Frame>,
    motion: Option<Motion>,
    heading: Heading,
    settings: ImageMotion,
    pending: Option<Frame>,
    scroll: f64,
    failed: bool,
    pointer: Option<(i32, i32)>,
    focus: Option<Control>,
}

/// The decoded image readiness channel, reusable across view lifetimes.
///
/// ```
/// let loader = stilra_app::image_view::ImageLoader::new()?;
/// let readiness = loader.readiness();
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ImageLoader {
    commands: mpsc::Sender<(u64, PathBuf)>,
    replies: mpsc::Receiver<(u64, Option<Image>)>,
    ready: Arc<EventFd>,
    generation: u64,
    settings: ImageMotion,
}

impl ImageLoader {
    pub fn new() -> io::Result<Self> {
        Self::with_motion(ImageMotion::session())
    }

    /// A loader whose views use `motion`, for hosts that parsed their own config.
    pub fn with_motion(motion: ImageMotion) -> io::Result<Self> {
        let (commands, requests) = mpsc::channel::<(u64, PathBuf)>();
        let (results, replies) = mpsc::channel();
        let ready = Arc::new(EventFd::new(0, false)?);
        let signal = ready.clone();
        thread::Builder::new()
            .name("image-view-decode".into())
            .spawn(move || {
                while let Ok(mut request) = requests.recv() {
                    for latest in requests.try_iter() {
                        request = latest;
                    }

                    if results.send((request.0, read::image(&request.1))).is_err()
                        || signal.signal(1).is_err()
                    {
                        break;
                    }
                }
            })?;

        Ok(Self {
            commands,
            replies,
            ready,
            generation: 0,
            settings: motion,
        })
    }

    /// Apply configured motion to views created from now on.
    pub fn set_motion(&mut self, motion: ImageMotion) {
        self.settings = motion;
    }

    pub fn readiness(&self) -> impl AsFd + use<> {
        self.ready.clone()
    }

    pub fn readiness_signal(&self) -> Arc<EventFd> {
        self.ready.clone()
    }

    fn load(&mut self, path: &Path) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        let _ = self.commands.send((self.generation, path.to_owned()));

        self.generation
    }

    pub fn receive(&mut self, view: Option<&mut ImageView>) -> io::Result<bool> {
        self.ready.read()?;
        let Some(view) = view else {
            self.replies.try_iter().for_each(drop);
            return Ok(false);
        };

        let mut changed = false;

        for (generation, image) in self.replies.try_iter() {
            if let Some((expected, index)) = view.request
                && generation == expected
            {
                view.request = None;
                view.decoded(index, image);
                changed = true;
            }
        }

        Ok(changed)
    }
}

/// A control routed back to the host window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Open,
    Close,
    Previous,
    Next,
}

impl ImageView {
    pub fn new(paths: Vec<PathBuf>, selected: usize, loader: &mut ImageLoader) -> Self {
        let request = paths
            .get(selected)
            .map(|path| (loader.load(path), selected));
        Self {
            paths,
            selected,
            request,
            base: None,
            motion: None,
            heading: Heading::Next,
            settings: loader.settings,
            pending: None,
            scroll: 0.0,
            failed: false,
            pointer: None,
            focus: None,
        }
    }

    pub fn focus_open(&mut self) {
        self.focus = Some(Control::Open);
    }

    fn step_target(&self, control: Control) -> Option<usize> {
        let count = self.paths.len();

        match control {
            Control::Previous if self.selected < count => self.selected.checked_sub(1),
            Control::Next if count > 1 && self.selected < count => {
                let next = self.selected + 1;
                Some(if next < count { next } else { 0 })
            }
            _ => None,
        }
    }

    fn select(&mut self, index: usize, heading: Heading, loader: &mut ImageLoader) {
        self.selected = index;
        self.heading = heading;
        self.pending = None;
        self.request = None;
        self.failed = false;
        let base = self.base.as_ref().is_some_and(|frame| frame.index == index);

        if let Some(motion) = &mut self.motion {
            if base || motion.frame.index == index {
                motion.direct(monotonic_ns(), !base);
                return;
            }
        } else if base {
            return;
        }

        self.request = Some((loader.load(&self.paths[index]), index));
    }

    fn decoded(&mut self, index: usize, image: Option<Image>) {
        let Some(image) = image else {
            self.failed = true;
            return;
        };

        let frame = Frame { index, image };

        // The opening image enters like any other, over the empty stage.
        if self.settings.style == TransitionStyle::None {
            self.base = Some(frame);
        } else if self.motion.is_some() {
            self.pending = Some(frame);
        } else {
            self.begin_motion(frame, monotonic_ns());
        }
    }

    fn begin_motion(&mut self, frame: Frame, now: u64) {
        self.motion = Some(Motion::new(
            frame,
            self.heading,
            now,
            self.settings.duration,
        ));
    }

    pub fn animating(&self) -> bool {
        self.motion.is_some()
    }

    pub fn advance(&mut self, now: u64) {
        if self
            .motion
            .as_ref()
            .is_some_and(|motion| motion.finished(now))
        {
            let motion = self.motion.take().expect("active motion");

            if motion.forward() {
                self.base = Some(motion.frame);
            }

            if let Some(frame) = self.pending.take() {
                self.begin_motion(frame, now);
            }
        }
    }
}
