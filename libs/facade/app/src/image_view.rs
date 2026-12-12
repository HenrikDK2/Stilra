//! Image decoding and host adaptation for the shared [`stilra_ui::widgets::ImageView`].

mod read;

use std::{
    fs, io,
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

use stilra_sys::{eventfd::EventFd, time::monotonic_ns};

use crate::{
    motion::MotionPreference,
    overlay::Input,
    ui::widgets::{ImageInput, ImageMotion, ImageSource, ImageView, Picture, TransitionStyle},
    wl::{BUTTON_LEFT, PointerEvent},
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
        Input::Pointer(PointerEvent::Scroll {
            vertical,
            notches,
            stop,
            ..
        }) => ImageInput::Scroll {
            vertical,
            notches: notches.1,
            stop: stop.1,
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

/// The decoded image readiness channel, reusable across view lifetimes.
///
/// ```
/// let loader = stilra_app::image_view::ImageLoader::new()?;
/// let readiness = loader.readiness();
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ImageLoader {
    commands: mpsc::Sender<(u64, PathBuf)>,
    replies: mpsc::Receiver<(u64, Option<Picture>)>,
    ready: Arc<EventFd>,
    generation: u64,
    settings: ImageMotion,
}

impl ImageSource for ImageLoader {
    fn load(&mut self, path: &Path) -> u64 {
        self.generation = self.generation.wrapping_add(1);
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

                    let picture = read::image(&request.1).map(|image| Picture {
                        width: image.width,
                        height: image.height,
                        pixels: image.pixels,
                    });

                    if results.send((request.0, picture)).is_err() || signal.signal(1).is_err() {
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

    pub fn receive(&mut self, view: Option<&mut ImageView>) -> io::Result<bool> {
        self.ready.read()?;
        let Some(view) = view else {
            self.replies.try_iter().for_each(drop);
            return Ok(false);
        };

        let mut changed = false;

        for (generation, image) in self.replies.try_iter() {
            changed |= view.receive(generation, image, monotonic_ns());
        }

        Ok(changed)
    }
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
        let reply = loader.replies.recv_timeout(Duration::from_secs(3));
        if reply.is_err() && path == pipe {
            // Release a stuck reader before reporting the regression.
            drop(
                fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(&pipe)
                    .unwrap(),
            );
        }
        let (generation, picture) = reply.unwrap();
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
