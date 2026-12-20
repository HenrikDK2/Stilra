//! Image decoding and host adaptation for the shared [`stilra_ui::widgets::ImageView`].

mod prefetch;
mod read;

use std::{
    fs, io,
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

pub use read::{FORMATS, neighbors, supported_path};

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
    let source = stilra_config::default_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_default();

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
    settings: ImageMotion,
}

impl ImageSource for ImageLoader {
    fn load(&mut self, path: &Path) -> u64 {
        self.generation = self.generation.wrapping_add(1);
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
        let _ = self.commands.send((self.generation, path.to_owned()));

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
                    if signal.signal(1).is_err() {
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
            settings: motion,
        })
    }

    /// Release decoded neighbours and discard queued or late replies when a view closes.
    pub fn cancel(&mut self) {
        *self.mailbox.lock().unwrap() = Mailbox::default();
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
            // opt-switch: owner=lead since=2026-12-17
            if shown && stilra_sys::opt!("image-view-prefetch") {
                stilra_sys::opt_active!("image-view-prefetch");
                let mut adjacent: Vec<PathBuf> = Vec::new();
                for path in view.adjacent() {
                    if !adjacent.iter().any(|known| known == path) {
                        adjacent.push(path.to_owned());
                    }
                }
                self.prefetch.want(adjacent.clone(), adjacent);
            }
            shown
        }))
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

#[test]
fn shared_loader_rejects_fifo_and_oversize_then_opens_a_linked_image() {
    use std::{env, os::unix::fs::symlink, process::Command, time::Duration};

    let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let pipe = dir.path().join("pipe.ppm");
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    let mut read = |path: &Path| {
        let expected = loader.load(path);
        let ready =
            stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap();
        if !ready && path == pipe {
            // Release a stuck reader before reporting the regression.
            drop(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe)
                    .unwrap(),
            );
        }
        assert!(ready);
        loader.ready.read().unwrap();
        let (generation, picture) = loader.mailbox.lock().unwrap().reply.take().unwrap();
        assert_eq!(generation, expected);
        picture
    };
    assert!(read(&pipe).is_none());
    let large = dir.path().join("large.ppm");
    let valid = dir.path().join("valid.ppm");
    let link = dir.path().join("linked.ppm");
    let image = b"P3 1 1 255 255 0 0\n";
    fs::write(&large, image).unwrap();
    fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len((256 << 20) + 1)
        .unwrap();
    assert!(read(&large).is_none());
    fs::write(&valid, image).unwrap();
    symlink(valid, &link).unwrap();
    let picture = read(&link).unwrap();
    assert_eq!((picture.width, picture.height), (1, 1));
}

#[test]
fn pending_decode_replies_keep_only_the_latest_generation() {
    use std::{env, time::Duration};

    let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let valid = dir.path().join("valid.ppm");
    fs::write(&valid, b"P3 1 1 255 255 0 0\n").unwrap();
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    for _ in 0..3 {
        loader.load(&valid);
        assert!(
            stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap()
        );
        loader.ready.read().unwrap();
    }
    let mut view = ImageView::new(vec![valid.clone()], 0, &mut loader);
    let ready = loader.readiness();
    assert!(stilra_sys::event::wait_readable(ready.as_fd(), Duration::from_secs(3)).unwrap());
    assert!(loader.receive(Some(&mut view)).unwrap());
    assert!(!loader.receive(Some(&mut view)).unwrap());

    loader.load(&valid);
    assert!(stilra_sys::event::wait_readable(ready.as_fd(), Duration::from_secs(3)).unwrap());
    assert!(!loader.receive(None).unwrap());
    assert!(loader.mailbox.lock().unwrap().reply.is_none());
}

#[test]
fn decoded_pictures_arrive_with_their_reductions_built() {
    use std::{env, time::Duration};

    let dir = stilra_os::file_tree::Stage::with_prefix(&env::temp_dir(), ".viewer-").unwrap();
    let path = dir.path().join("four.ppm");
    fs::write(&path, format!("P3 4 4 255 {}\n", "255 0 0 ".repeat(16))).unwrap();
    let mut loader = ImageLoader::with_motion(motion_from_config("")).unwrap();
    loader.load(&path);
    assert!(
        stilra_sys::event::wait_readable(loader.ready.as_fd(), Duration::from_secs(3)).unwrap()
    );
    let (_, picture) = loader.mailbox.lock().unwrap().reply.take().unwrap();
    assert_eq!(picture.unwrap().levels.levels(), 2);
}
