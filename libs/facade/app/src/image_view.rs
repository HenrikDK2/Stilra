//! Shared image navigation, loading and presentation for embedded and standalone views.

mod paint;
mod read;

use std::{
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

use stilra_image::Image;
use stilra_sys::{eventfd::EventFd, time::monotonic_ns};

pub use paint::Layout;
pub use read::{FORMATS, neighbors, supported_path};

const FADE_NS: u64 = 150_000_000;

struct Frame {
    index: usize,
    image: Image,
}

struct Fade {
    frame: Frame,
    start: u64,
    from: f64,
    forward: bool,
}

impl Fade {
    fn amount(&self, now: u64) -> f64 {
        let progress = now.saturating_sub(self.start) as f64 / FADE_NS as f64;

        if self.forward {
            (self.from + progress).min(1.0)
        } else {
            (self.from - progress).max(0.0)
        }
    }

    fn direct(&mut self, now: u64, forward: bool) {
        if self.forward != forward {
            self.from = self.amount(now);
            self.start = now;
            self.forward = forward;
        }
    }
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
    fade: Option<Fade>,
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
}

impl ImageLoader {
    pub fn new() -> io::Result<Self> {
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
        })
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
            fade: None,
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

    fn select(&mut self, index: usize, loader: &mut ImageLoader) {
        self.selected = index;
        self.pending = None;
        self.request = None;
        self.failed = false;
        let base = self.base.as_ref().is_some_and(|frame| frame.index == index);

        if let Some(fade) = &mut self.fade {
            if base || fade.frame.index == index {
                fade.direct(monotonic_ns(), !base);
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

        if self.base.is_none() {
            self.base = Some(frame);
        } else if self.fade.is_some() {
            self.pending = Some(frame);
        } else {
            self.begin_fade(frame, monotonic_ns());
        }
    }

    fn begin_fade(&mut self, frame: Frame, now: u64) {
        self.fade = Some(Fade {
            frame,
            start: now,
            from: 0.0,
            forward: true,
        });
    }

    pub fn animating(&self) -> bool {
        self.fade.is_some()
    }

    pub fn advance(&mut self, now: u64) {
        if let Some(fade) = &self.fade {
            let finished = if fade.forward {
                fade.amount(now) == 1.0
            } else {
                fade.amount(now) == 0.0
            };

            if finished {
                let fade = self.fade.take().expect("active fade");

                if fade.forward {
                    self.base = Some(fade.frame);
                }

                if let Some(frame) = self.pending.take() {
                    self.begin_fade(frame, now);
                }
            }
        }
    }
}
