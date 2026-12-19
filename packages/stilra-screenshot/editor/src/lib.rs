//! Standalone still-capture editor using Wayland layer shell.

use std::{
    collections::BTreeMap,
    error::Error,
    ops::ControlFlow,
    path::{Path, PathBuf},
    thread::JoinHandle,
};

use stilra_config::Look;
use stilra_image::{Image, Level, Png};
use stilra_ui::{Rect, Rgba, Shapes, Text, TextEdit};
use stilra_wlclient::{
    OutputId, Seat, Source,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    still::{Capture, Still},
    wayland_client::delegate_noop,
};

use annotations::{Point, Tool};
use selection::Selection;
use stilra_app::text_field::{Clipboard, ClipboardClient, Paste};
use stilra_app::{LayerViews, OutputModel, Runtime, Size};
use topology::Topology;

mod annotations;
mod capture;
mod destination;
mod export;
mod input;
mod lifecycle;
mod paint;
mod raster;
mod selection;
mod toolbar;
mod topology;
mod view;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Run the capture editor with a destination and optional compositor topology.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let folder = std::path::PathBuf::from("/tmp/screenshots");
/// stilra_screenshot_editor::run(folder, std::env::args().skip(1))?;
/// # Ok(())
/// # }
/// ```
pub fn run(folder: PathBuf, args: impl IntoIterator<Item = String>) -> Result<()> {
    if let Some(worker) = edit(folder, Topology::parse(args)?)? {
        stilra_sys::memory::release_unused_heap();
        let _ = worker.join();
    }

    Ok(())
}

/// The runtime's `io::Result` edge for the editor's boxed errors.
fn io_error(error: Box<dyn Error>) -> std::io::Error {
    std::io::Error::other(error.to_string())
}

fn edit(folder: PathBuf, launch: Topology) -> Result<Option<JoinHandle<()>>> {
    let (mut source, globals) = Source::<Editor>::connect()?;
    let mut capture = Capture::new(source.connection())?;
    let names: Vec<_> = capture.outputs().map(str::to_owned).collect();

    if launch.full {
        let output = launch
            .preferred
            .as_ref()
            .filter(|name| names.contains(name))
            .or_else(|| names.first())
            .ok_or("no output")?;
        save_output(&mut capture, output, &folder)?;
        return Ok(None);
    }

    let mut frames = BTreeMap::new();

    for name in names {
        let frame = capture.output(&name)?;
        frames.insert(name, frame);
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
    let mut editor = Editor {
        displays: LayerViews::bind(&globals, &queue)?,
        seat,
        cursor_shapes: globals.try_bind(&queue, 1),
        pointer_feedback: Default::default(),
        animate_pointer: stilra_app::animations::enabled(),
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
        files: stilra_desktop::executable("files"),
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

    if let Some(clipboard) = &editor.text_clipboard {
        clipboard.watch(&mut runtime)?;
    }

    runtime.run_until(&mut editor, |editor| {
        if editor.lifecycle.closed() {
            return Ok(ControlFlow::Break(()));
        }

        let capture_due = editor.capture_due();

        if capture_due.is_some() {
            return Ok(ControlFlow::Continue(capture_due));
        }

        editor.apply_pending();

        if editor.lifecycle.closed() {
            return Ok(ControlFlow::Break(()));
        }

        if editor.lifecycle.destination_pending() {
            return Ok(ControlFlow::Continue(None));
        }

        let caret = editor.advance_caret();

        if editor.update(&queue).map_err(io_error)?.is_none() {
            return Ok(ControlFlow::Break(()));
        }

        Ok(ControlFlow::Continue(caret))
    })?;

    // Drop the editor and its captures before waiting for the clipboard offer to end.
    let clipboard = editor.clipboard.take();
    drop(editor.displays);
    connection.flush()?;

    Ok(clipboard)
}

fn save_output(capture: &mut Capture, output: &str, folder: &Path) -> Result<()> {
    let still = capture.output(output)?;
    let image = Image {
        width: still.size.width as usize,
        height: still.size.height as usize,
        pixels: still.pixels,
    };

    let png = Png::with_level(Level::Fast).write(&image)?;
    export::write(&png, folder)?;

    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Region,
    Window,
    Output,
}

#[derive(Default)]
struct Display {
    bounds: Rect,
    scale: stilra_ui::Scale,
    revision: u64,
    dirty: bool,
    animated: bool,
    pixels: Vec<u32>,
    previous: Vec<u32>,
    scratch: Vec<u32>,
}

impl OutputModel for Display {
    type History = ();

    fn reset(&mut self) {
        self.revision = 0;
        self.dirty = true;
        self.animated = false;
        self.previous.clear();
        self.scratch.clear();
    }
}

struct Editor {
    displays: LayerViews<Display>,
    capture: Capture,
    frames: BTreeMap<String, Still>,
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

    fn png(&mut self) -> Result<Vec<u8>> {
        let selection = self.selection.as_ref().ok_or("no selection")?;
        let crop = selection
            .crop
            .rect()
            .filter(|crop| !crop.is_empty())
            .ok_or("empty crop")?;
        let bounds = self.bounds(selection.output).ok_or("output disappeared")?;
        let output = self
            .displays
            .outputs()
            .get(selection.output)
            .ok_or("output disappeared")?;
        let still = self.frames.get(output.name()).ok_or("no output pixels")?;
        let (area, still) = selection.source(bounds, still);
        let crop = selection::pixel_rect(crop, area, still);

        if crop.is_empty() {
            return Err("empty crop".into());
        }

        if selection.marks.is_empty() {
            return Ok(export::png(&still.pixels, still.size.width as usize, crop)?);
        }

        // The last presentation is in previous. The next draw overwrites
        // pixels completely, including after a failed export.
        let mut fallback = Vec::new();
        let pixels = self
            .displays
            .get_mut(selection.output)
            .map(|display| &mut display.pixels)
            .filter(|pixels| pixels.capacity() >= still.pixels.len())
            .unwrap_or(&mut fallback);
        pixels.clone_from(&still.pixels);
        selection
            .marks
            .render(pixels, extent(still.size), &mut self.text);

        Ok(export::png(pixels, still.size.width as usize, crop)?)
    }
}

fn extent(size: Size) -> Rect {
    Rect::new(0, 0, size.width as i32, size.height as i32)
}

stilra_app::layer_views!(Editor, displays);
stilra_wlclient::delegate_seat!(Editor);
delegate_noop!(Editor: ignore WpCursorShapeManagerV1);
delegate_noop!(Editor: ignore WpCursorShapeDeviceV1);
