//! Standalone still-capture editor using Wayland layer shell.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use std::{
    collections::BTreeMap,
    ops::ControlFlow,
    path::{Path, PathBuf},
    thread::JoinHandle,
};

use screenshot_annotations::{Point, Selection, Tool, raster::extent};
use stilra_app::{
    LayerViews, Runtime, Size,
    text_field::{Clipboard, ClipboardClient, Paste},
};
use stilra_config::Look;
use stilra_image_api::Image;
use stilra_image_encode::{Level, Png};
use stilra_log::StallGuard;
use stilra_ui::{Rect, Rgba, Shapes, Text, TextEdit};
use stilra_wlclient::{
    OutputId, Seat, Source,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    still::{Capture, Still},
    wayland_client::{
        delegate_noop,
        protocol::{wl_compositor::WlCompositor, wl_region::WlRegion, wl_shm::Format},
    },
};

use topology::Topology;
use view::Display;

#[doc(hidden)]
pub mod bench_api;
mod capture;
mod destination;
mod error;
mod export;
mod input;
mod lifecycle;
mod paint;
mod topology;
mod view;

use screenshot_toolbar::{self as toolbar, Mode};

pub use error::{Error, Result};

/// Run the capture editor with a destination and optional compositor topology.
///
/// ```no_run
/// # fn main() -> stilra_screenshot_editor::Result<()> {
/// let folder = std::path::PathBuf::from("/tmp/screenshots");
/// stilra_screenshot_editor::run(folder, std::env::args().skip(1))?;
/// # Ok(())
/// # }
/// ```
pub fn run(folder: PathBuf, args: impl IntoIterator<Item = String>) -> Result<()> {
    if let Some(worker) = edit(folder, Topology::parse(args)?)? {
        stilra_sys::memory::release_unused_heap();
        if worker.join().is_err() {
            stilra_log::warn!(
                "action",
                operation = "clipboard",
                "screenshot clipboard worker panicked"
            );
        }
    }

    Ok(())
}

fn edit(folder: PathBuf, launch: Topology) -> Result<Option<JoinHandle<()>>> {
    let (mut source, globals) = Source::<Editor>::connect()?;
    let mut capture =
        Capture::new(source.connection()).map_err(|error| Error::Capture(error.to_string()))?;
    let names: Vec<_> = capture.outputs().map(str::to_owned).collect();

    if launch.full {
        let output = launch.full_output(&names)?;
        save_output(&mut capture, output, &folder)?;
        return Ok(None);
    }

    let mut frames = BTreeMap::new();

    for name in names {
        let _stall = StallGuard::start("screenshot", "capture_output", 250);
        let frame = capture
            .output(&name)
            .map_err(|error| Error::Capture(error.to_string()))?;
        frames.insert(name, std::sync::Arc::new(frame));
    }

    let queue = source.handle();
    let look = Look::load();
    let seat = Seat::<OutputId>::builder()
        .pointer()
        .keyboard()
        .bind(&globals, &queue)?;
    let text_clipboard = Clipboard::for_seat(&globals, &queue, &seat)?;
    let mut text = Text::new(&look.font, &look.mono);
    let mode_widths = toolbar::Toolbar::measure_modes(&mut text);
    let destinations = stilra_app::Completions::new(1)?;
    let compositor: WlCompositor = globals.bind(&queue, 4)?;
    let exports = stilra_app::Completions::new(1)?;
    let mut editor = Editor {
        exports: exports.lane("screenshot-export", 1, export::Job::run)?,
        empty_input: compositor.create_region(&queue, ()),
        displays: LayerViews::bind_format(&globals, &queue, Format::Argb8888)?,
        seat,
        cursor_shapes: globals.try_bind(&queue, 1),
        pointer_feedback: Default::default(),
        animate_pointer: stilra_app::motion::MotionPreference::session().enabled(),
        queue: queue.clone(),
        text_clipboard,
        text,
        mode_widths,
        shapes: Shapes::default(),
        capture,
        frames,
        topology: launch,
        folder,
        look,
        mode: Mode::Region,
        controls: toolbar::Controls::default(),
        target: None,
        files: stilra_desktop_launch::executable("files"),
        destinations: destinations.workers(),
        lifecycle: lifecycle::Lifecycle::default(),
        tool: Tool::Select,
        color: toolbar::COLORS[0],
        width: 3,
        revision: 1,
        selection: None,
        pointer: None,
        press_route: input::PressRoute::default(),
        focus: None,
        focus_owner: None,
        previous_crop: None,
        context: None,
        typing: None,
        typing_focused: false,
        caret_damage: None,
        clipboard: None,
        notice: None,
    };

    source.roundtrip(&mut editor)?;

    let connection = source.connection().clone();
    let mut runtime = Runtime::new(source)?;
    runtime.on_completions(destinations, Editor::destination_reply)?;
    runtime.on_completions(exports, Editor::export_reply)?;

    if let Some(clipboard) = &editor.text_clipboard {
        clipboard.watch(&mut runtime)?;
    }

    runtime.run_until(&mut editor, |editor| update(editor, &queue))?;

    // Drop the editor and its captures before waiting for the clipboard offer to end.
    let clipboard = editor.clipboard.take();
    drop(editor.displays);
    connection.flush()?;

    Ok(clipboard)
}

fn save_output(capture: &mut Capture, output: &str, folder: &Path) -> Result<()> {
    let _stall = StallGuard::start("screenshot", "save_output", 250);
    let still = capture
        .output(output)
        .map_err(|error| Error::Capture(error.to_string()))?;
    let image = Image {
        width: still.size.width as usize,
        height: still.size.height as usize,
        pixels: still.pixels,
    };

    let png = Png::with_level(Level::Fast).write(&image)?;
    export::write(&png, folder)?;

    Ok(())
}

struct Editor {
    displays: LayerViews<Display>,
    empty_input: WlRegion,
    capture: Capture,
    frames: BTreeMap<String, std::sync::Arc<Still>>,
    exports: stilra_app::Lane<export::Job>,
    topology: Topology,
    seat: Seat<OutputId>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    pointer_feedback: stilra_ui::interact::PointerFeedback<(OutputId, input::Hit)>,
    animate_pointer: bool,
    queue: stilra_wlclient::wayland_client::QueueHandle<Self>,
    text_clipboard: Option<Clipboard>,
    look: Look,
    text: Text,
    mode_widths: [i32; 3],
    shapes: Shapes,
    folder: PathBuf,
    mode: Mode,
    controls: toolbar::Controls,
    target: Option<(OutputId, Point)>,
    files: Option<PathBuf>,
    destinations: stilra_app::WorkerPool<destination::Reply>,
    lifecycle: lifecycle::Lifecycle,
    tool: Tool,
    color: Rgba,
    width: i32,
    revision: u64,
    selection: Option<Selection>,
    pointer: Option<(OutputId, Point)>,
    press_route: input::PressRoute,
    focus: Option<usize>,
    focus_owner: Option<u32>,
    previous_crop: Option<(Selection, Mode)>,
    context: Option<(OutputId, Rect)>,
    typing: Option<TextEdit>,
    typing_focused: bool,
    caret_damage: Option<Rect>,
    notice: Option<String>,
    clipboard: Option<JoinHandle<()>>,
}

stilra_app::delegate_text_clipboard!(Editor);

impl ClipboardClient for Editor {
    fn text_clipboard(&mut self) -> Option<&mut Clipboard> {
        self.text_clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: Paste) {
        if self.lifecycle.accepts_input()
            && self.seat.keyboard_focus().is_some()
            && self.typing.as_mut().is_some_and(|edit| paste.apply(edit))
        {
            self.change();
        }
    }
}

enum Command {
    Copy,
    Save(PathBuf),
    ChooseDestination(destination::Intent),
}

impl Editor {
    fn change(&mut self) {
        self.revision += 1;
        self.caret_damage = None;
    }

    fn change_output(&mut self, id: u32) {
        if let Some(display) = self.displays.get_mut(id) {
            display.dirty = true;
        }
        self.caret_damage = None;
    }

    fn bounds(&self, id: u32) -> Option<Rect> {
        self.displays
            .iter()
            .find(|(output, _)| *output == id)
            .map(|(_, view)| view.bounds)
    }
}

stilra_app::layer_views!(Editor, displays);
stilra_wlclient::delegate_seat!(Editor);
delegate_noop!(Editor: ignore WpCursorShapeManagerV1);
delegate_noop!(Editor: ignore WpCursorShapeDeviceV1);

fn update(
    editor: &mut Editor,
    queue: &stilra_wlclient::wayland_client::QueueHandle<Editor>,
) -> std::io::Result<ControlFlow<(), Option<u64>>> {
    if editor.lifecycle.closed() && !editor.lifecycle.exporting() {
        return Ok(ControlFlow::Break(()));
    }

    if editor.lifecycle.waiting() {
        if editor.update(queue).map_err(Error::into_io)?.is_none() {
            return Ok(ControlFlow::Break(()));
        }
        if editor
            .displays
            .iter()
            .any(|(_, display)| !display.transparent && !display.bounds.is_empty())
        {
            return Ok(ControlFlow::Continue(None));
        }
    }
    let capture_due = editor.capture_due();

    if capture_due.is_some() {
        return Ok(ControlFlow::Continue(capture_due));
    }

    editor.apply_pending();

    if editor.lifecycle.exporting() {
        if editor.lifecycle.closed() {
            editor.displays.hide();
        }
        return Ok(ControlFlow::Continue(None));
    }
    if editor.lifecycle.closed() {
        return Ok(ControlFlow::Break(()));
    }

    if editor.lifecycle.destination_pending() {
        return Ok(ControlFlow::Continue(None));
    }

    let caret = editor.advance_caret();

    if editor.update(queue).map_err(Error::into_io)?.is_none() {
        return Ok(ControlFlow::Break(()));
    }

    Ok(ControlFlow::Continue(caret))
}
