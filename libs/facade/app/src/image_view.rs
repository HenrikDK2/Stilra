//! Image decoding and host adaptation for the shared [`stilra_ui::widgets::ImageView`].

mod prefetch;
mod read;

use std::{
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

use stilra_sys::{eventfd::EventFd, time::monotonic_ns};

use crate::{
    ScrollFeed,
    motion::MotionPreference,
    overlay::Input,
    ui::{
        Pyramid,
        widgets::{ImageInput, ImageMotion, ImageSource, ImageView, Picture, TransitionStyle},
    },
    wl::{BUTTON_LEFT, PinchPhase, PointerEvent},
};

pub use read::neighbors;
pub use stilra_image_decode::{FORMATS, supported_path};

const DURATION_MS: u64 = 220;

/// The settings in a config text the host already read, such as an explicit `--config`.
///
/// ```
/// use stilra_app::image_view::motion_from_config;
/// let motion = motion_from_config("image-viewer {\n transition = none\n}\n");
/// ```
pub fn motion_from_config(source: &str) -> ImageMotion {
    motion_from_source(source, &MotionPreference::from_sources([source]))
}

/// The session's config at the default path, for hosts without a config of their own.
pub fn motion_session() -> ImageMotion {
    let source = stilra_config::default_source().unwrap_or_default();

    motion_from_source(&source, &MotionPreference::session())
}

pub fn motion_from_source(source: &str, motion: &MotionPreference) -> ImageMotion {
    let style = stilra_config::block_settings(source, "image-viewer")
        .filter(|(key, _)| *key == "transition")
        .filter_map(|(_, value)| TransitionStyle::parse(value.trim()))
        .last()
        .unwrap_or(TransitionStyle::Slide);

    ImageMotion::new(style, motion.duration_ns(DURATION_MS))
}

/// A viewer input for the shared view, when it is one the view reads.
pub fn view_input(input: Input) -> Option<ImageInput> {
    Some(match input {
        Input::Key(event) => ImageInput::Key {
            sym: event.sym,
            shift: event.mods.shift(),
            ctrl: event.mods.ctrl(),
        },
        Input::Pointer(PointerEvent::Enter { x, y } | PointerEvent::Move { x, y }) => {
            ImageInput::Move(x, y)
        }
        Input::Pointer(PointerEvent::Leave) => ImageInput::Leave,
        Input::Pointer(event @ PointerEvent::Scroll { mods, .. }) => ImageInput::Scroll {
            axes: ScrollFeed::axes(event)?,
            ctrl: mods.ctrl(),
        },
        Input::Pointer(PointerEvent::Pinch { phase, scale, x, y }) => match phase {
            PinchPhase::Begin => ImageInput::PinchBegin(x, y),
            PinchPhase::Update => ImageInput::Pinch(scale),
            PinchPhase::End => ImageInput::PinchEnd,
            PinchPhase::Cancel => ImageInput::PinchCancel,
        },
        Input::Pointer(PointerEvent::Button {
            pressed,
            button: BUTTON_LEFT,
            x,
            y,
        }) => {
            if pressed {
                ImageInput::Press(x, y)
            } else {
                ImageInput::Release(x, y)
            }
        }
        _ => return None,
    })
}

type Reply = (u64, Option<Picture>);

#[derive(Default)]
struct Mailbox {
    requested: Option<u64>,
    reply: Option<Reply>,
}

impl Mailbox {
    fn publish(&mut self, reply: Reply) -> bool {
        if self.requested != Some(reply.0) {
            return false;
        }
        self.reply = Some(reply);
        true
    }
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
    prefetch: prefetch::Prefetch,
    mailbox: Arc<Mutex<Mailbox>>,
    ready: Arc<EventFd>,
    generation: u64,
    /// The picture of `generation` is on screen.
    shown: bool,
    /// Nobody can step to a neighbour while the window is hidden.
    hidden: bool,
    settings: ImageMotion,
}

impl ImageSource for ImageLoader {
    fn load(&mut self, path: &Path) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.shown = false;
        self.mailbox.lock().unwrap().requested = Some(self.generation);
        // Navigation cancels decode-ahead; a prefetched `path` stays for the worker. Switched
        // off, the cache empties so every load decodes.
        // opt-switch: owner=lead since=2026-12-17
        let keep = if stilra_sys::opt!("image-view-prefetch") {
            vec![path.to_owned()]
        } else {
            Vec::new()
        };
        self.prefetch.want(keep, Vec::new());
        if self
            .commands
            .send((self.generation, path.to_owned()))
            .is_err()
        {
            crate::log("image decode", "worker disconnected");
            self.mailbox
                .lock()
                .unwrap()
                .publish((self.generation, None));
            if let Err(error) = self.ready.signal(1) {
                crate::log("image decode readiness", error);
            }
        }

        self.generation
    }

    fn motion(&self) -> ImageMotion {
        self.settings
    }

    fn now(&self) -> u64 {
        monotonic_ns()
    }
}

impl ImageLoader {
    pub fn new() -> io::Result<Self> {
        Self::with_motion(motion_session())
    }

    /// A loader whose views use `motion`, for hosts that parsed their own config.
    pub fn with_motion(motion: ImageMotion) -> io::Result<Self> {
        let (commands, requests) = mpsc::channel::<(u64, PathBuf)>();
        let mailbox = Arc::new(Mutex::new(Mailbox::default()));
        let output = Arc::downgrade(&mailbox);
        let ready = Arc::new(EventFd::new(0, false)?);
        let signal = ready.clone();
        let (prefetch, prefetched) = prefetch::Prefetch::new(picture)?;
        thread::Builder::new()
            .name("image-view-decode".into())
            .spawn(move || {
                while let Ok(mut request) = requests.recv() {
                    for latest in requests.try_iter() {
                        request = latest;
                    }

                    let Some(slot) = output.upgrade() else {
                        break;
                    };
                    // Each view waits only for its most recent generation. Drop
                    // superseded pixels before decoding another image.
                    let stale = {
                        let mut mailbox = slot.lock().unwrap();
                        if mailbox.requested != Some(request.0) {
                            continue;
                        }
                        mailbox.reply.take()
                    };
                    drop(stale);

                    let picture = match prefetched.take(&request.1) {
                        Some(cached) => cached,
                        None if slot.lock().unwrap().requested != Some(request.0) => continue,
                        None => picture(&request.1),
                    };

                    if !slot.lock().unwrap().publish((request.0, picture)) {
                        continue;
                    }

                    if let Err(error) = signal.signal(1) {
                        crate::log("image decode readiness", error);
                        break;
                    }
                }
            })?;

        Ok(Self {
            commands,
            prefetch,
            mailbox,
            ready,
            generation: 0,
            shown: false,
            hidden: false,
            settings: motion,
        })
    }

    /// Release decoded neighbours and discard queued or late replies when a view closes.
    pub fn cancel(&mut self) {
        *self.mailbox.lock().unwrap() = Mailbox::default();
        self.shown = false;
        self.prefetch.want(Vec::new(), Vec::new());
    }

    pub fn readiness(&self) -> impl AsFd + use<> {
        self.ready.clone()
    }

    pub fn readiness_signal(&self) -> Arc<EventFd> {
        self.ready.clone()
    }

    pub fn receive(&mut self, view: Option<&mut ImageView>) -> io::Result<bool> {
        self.ready.read()?;
        let reply = self.mailbox.lock().unwrap().reply.take();
        Ok(view.zip(reply).is_some_and(|(view, (generation, image))| {
            let shown = view.receive(generation, image, monotonic_ns());
            self.shown |= shown;
            if shown {
                self.look_ahead(view);
            }
            shown
        }))
    }

    /// Follow the window's visibility. A hidden window gives its decoded neighbours back, up
    /// to 192 MiB, and keeps the picture it shows and any load under way. They are decoded
    /// again when the window returns.
    pub fn set_hidden(&mut self, hidden: bool, view: Option<&ImageView>) {
        if std::mem::replace(&mut self.hidden, hidden) == hidden || !self.shown {
            return;
        }

        if hidden {
            self.prefetch.want(Vec::new(), Vec::new());
        } else if let Some(view) = view {
            self.look_ahead(view);
        }
    }

    /// Decode the pictures one step away.
    fn look_ahead(&self, view: &ImageView) {
        // opt-switch: owner=lead since=2026-12-17
        if self.hidden || !stilra_sys::opt!("image-view-prefetch") {
            return;
        }

        stilra_sys::opt_active!("image-view-prefetch");
        // At most the next and the previous picture, which can be the same one.
        let mut adjacent: Vec<_> = view.adjacent().into_iter().map(Path::to_owned).collect();
        adjacent.dedup();
        self.prefetch.want(adjacent.clone(), adjacent);
    }
}

/// Decodes `path` with its reductions, built here so a large picture never stalls a paint.
fn picture(path: &Path) -> Option<Picture> {
    read::image(path).map(|image| Picture {
        levels: Pyramid::build(&image.pixels, (image.width, image.height)),
        width: image.width,
        height: image.height,
        pixels: image.pixels,
    })
}

#[cfg(test)]
mod tests;
