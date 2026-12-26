//! Still image viewer binary with the Files picker; decoding and input here, view and paint in stilra-ui.
#![forbid(unsafe_code)]

use std::{
    io,
    ops::ControlFlow,
    os::fd::AsFd,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use stilra_app::{
    Size,
    image_view::{FORMATS, ImageLoader, neighbors, view_input},
    overlay::Overlay,
    ui::{
        Rect,
        widgets::{ImageControl as Control, ImageLayout as Layout, ImageView},
    },
};

use stilra_desktop::file_picker::{FileType, PendingPicker, PickerOutcome, PickerRequest};
use stilra_sys::{event::Poll, eventfd::EventFd, time::monotonic_ns};

const SIZE: Size = Size::new(920, 688);
const MIN: Size = Size::new(480, 360);

fn main() {
    // PERF: cap glibc malloc arenas before image loader worker thread allocates.
    stilra_sys::memory::tune_heap(2);
    let _logs = stilra_log::init("image-viewer");
    stilra_app::command("image-viewer", run);
}

fn run() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);

    let path = if let Some(path) = args.next() {
        if args.next().is_some() {
            return Err(std::io::Error::other("Expected one image path"));
        }

        std::env::current_dir()?.join(path)
    } else {
        let Some(path) =
            choose(stilra_os_api::xdg::pictures_dir().or_else(stilra_os_api::xdg::home))?
        else {
            return Ok(());
        };
        path
    };
    let mut app = Viewer::new(path)?;
    let wake = app.loader.readiness();
    let hidden = std::cell::Cell::new(false);
    let header = Layout::new(Rect::new(0, 0, SIZE.width as i32, SIZE.height as i32), true).drag();
    Overlay::dialog("image-viewer", SIZE)
        .movable("Image Viewer", header)
        .resizable(MIN)
        .wake_on(wake.as_fd())
        .report_hidden(&hidden)
        .run(
            &mut app,
            |size| Layout::new(Rect::new(0, 0, size.width as i32, size.height as i32), true),
            (
                |app: &mut Viewer, input, layout: &Layout| {
                    match view_input(input)
                        .and_then(|event| app.view.input(layout, &mut app.loader, event))
                    {
                        Some(Control::Close) => app.closed = true,
                        Some(Control::Open) => app.choose(),
                        _ => {}
                    }

                    app.dirty |= app.view.take_changed();
                },
                |app: &Viewer, layout: &Layout, x, y| app.view.pointer_hit(layout, x, y),
            ),
            |app: &mut Viewer| {
                app.loader.set_hidden(hidden.get(), Some(&app.view));
                app.update()
            },
            |app, brush, layout, _| {
                app.view.paint(brush, layout, app.now);
                if app.open_error {
                    let area = brush.painter.clip().place(320, 40, 0.5, 0.85);
                    brush.frame(area, 8, brush.theme.popover, Some(brush.theme.border));
                    brush.label(
                        "Could not open the file chooser",
                        stilra_app::ui::widgets::Modal::BODY,
                        area,
                        brush.theme.text1,
                    );
                }
            },
        )?;

    Ok(())
}

struct Viewer {
    view: ImageView,
    loader: ImageLoader,
    folder: Option<PathBuf>,
    chooser: Option<Chooser>,
    /// Time of the latest update. All bands of a frame show the same moment.
    now: u64,
    dirty: bool,
    closed: bool,
    open_error: bool,
}

impl Viewer {
    fn new(path: PathBuf) -> io::Result<Self> {
        let folder = path.parent().map(PathBuf::from);
        let mut loader = ImageLoader::new()?;
        let (paths, index) = neighbors(path);
        let view = ImageView::new(paths, index, &mut loader);

        Ok(Self {
            view,
            loader,
            folder,
            chooser: None,
            now: monotonic_ns(),
            dirty: true,
            closed: false,
            open_error: false,
        })
    }

    fn chooser_error(&mut self, error: &io::Error) {
        stilra_log::warn!("chooser", "{error}");
        self.open_error = true;
        self.dirty = true;
    }
    fn choose(&mut self) {
        if self.chooser.is_some() {
            return;
        }

        self.open_error = false;
        self.dirty = true;
        match Chooser::start(self.folder.clone(), self.loader.readiness_signal()) {
            Ok(chooser) => self.chooser = Some(chooser),

            Err(error) => self.chooser_error(&error),
        }
    }

    fn update(&mut self) -> ControlFlow<(), bool> {
        if self.closed {
            return ControlFlow::Break(());
        }

        // The chooser shares this wake; drain it before polling the chooser reply.
        match self.loader.receive(Some(&mut self.view)) {
            Ok(changed) => self.dirty |= changed,
            Err(error) => stilra_log::warn!("loader", "{error}"),
        }

        if let Some(chooser) = &self.chooser {
            match chooser.reply.try_recv() {
                Ok(reply) => {
                    self.chooser = None;

                    match reply {
                        Ok(Some(path)) => {
                            self.folder = path.parent().map(PathBuf::from);
                            let (paths, index) = neighbors(path);
                            self.view = ImageView::new(paths, index, &mut self.loader);
                        }
                        Ok(None) => {}
                        Err(error) => self.chooser_error(&error),
                    }

                    self.view.focus_open();
                    self.dirty = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.chooser = None;
                    self.chooser_error(&io::Error::other("file chooser exited unexpectedly"));
                    self.view.focus_open();
                    self.dirty = true;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        self.dirty |= self.view.animating();
        self.now = monotonic_ns();
        self.view.advance(self.now);

        ControlFlow::Continue(std::mem::take(&mut self.dirty))
    }
}

fn choose(folder: Option<PathBuf>) -> io::Result<Option<PathBuf>> {
    spawn_picker(folder)?.wait().map(selected_path)
}

fn spawn_picker(folder: Option<PathBuf>) -> io::Result<PendingPicker> {
    let folder = folder.unwrap_or_else(|| PathBuf::from("/"));
    let filters = FORMATS
        .iter()
        .map(|(label, extensions)| FileType::new(*label, extensions.iter().copied()))
        .collect();

    let request = PickerRequest::files(folder, filters);
    match option_env!("STILRA_VIEWER_ZENITY") {
        Some(zenity) => request.spawn_with_zenity_fallback(zenity.as_ref()),
        None => request.spawn(),
    }
}

fn selected_path(outcome: PickerOutcome) -> Option<PathBuf> {
    match outcome {
        PickerOutcome::Selected(paths) => paths.into_iter().next(),
        PickerOutcome::Cancelled => None,
    }
}

struct Chooser {
    reply: mpsc::Receiver<io::Result<Option<PathBuf>>>,
    stop: EventFd,
    worker: Option<JoinHandle<()>>,
}

impl Chooser {
    fn start(folder: Option<PathBuf>, wake: Arc<EventFd>) -> io::Result<Self> {
        const STOP: u64 = 0;
        const PICKER: u64 = 1;
        let stop = EventFd::new(0, false)?;
        let poll = Poll::new()?;
        let mut picker = spawn_picker(folder)?;
        poll.watch(stop.as_fd(), STOP)?;
        poll.watch(picker.as_fd(), PICKER)?;
        let (send, reply) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("image-view-chooser".into())
            .spawn(move || {
                let result = loop {
                    match poll.wait() {
                        Ok(STOP) => return,
                        Ok(_) => match picker.read_ready() {
                            Ok(Some(outcome)) => break Ok(selected_path(outcome)),
                            Ok(None) => {}
                            Err(error) => break Err(error),
                        },
                        Err(error) => break Err(error),
                    }
                };

                let _ = send.send(result);
                let _ = wake.signal(1);
            })?;

        Ok(Self {
            reply,
            stop,
            worker: Some(worker),
        })
    }
}

impl Drop for Chooser {
    fn drop(&mut self) {
        let _ = self.stop.signal(1);

        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[test]
fn every_image_the_viewer_opens_is_listed_as_an_image() {
    use stilra_desktop::{FileCategory, file_category};

    for extension in FORMATS.iter().flat_map(|(_, extensions)| *extensions) {
        let name = format!("photo.{extension}");
        assert!(file_category(&name) == FileCategory::Image, "{name}");
    }

    // Files makes thumbnails for this JPEG suffix, so the viewer must open it too.
    assert!(stilra_app::image_view::supported_path(
        "photo.JFIF".as_ref()
    ));
}

#[test]
fn missing_chooser_is_visible_and_retryable() {
    let mut viewer = Viewer::new("/missing/image.png".into()).unwrap();
    let (send, reply) = mpsc::channel();
    viewer.chooser = Some(Chooser {
        reply,
        stop: EventFd::new(0, false).unwrap(),
        worker: None,
    });
    viewer.dirty = false;
    send.send(Err(io::ErrorKind::NotFound.into())).unwrap();
    let ControlFlow::Continue(repaint) = viewer.update() else {
        panic!("unexpected close");
    };

    assert!(repaint && viewer.open_error && viewer.chooser.is_none());
    assert!(!viewer.closed);
}
