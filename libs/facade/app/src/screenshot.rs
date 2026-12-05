//! Standalone still-capture editor using Wayland layer shell.

use std::{collections::BTreeMap, error::Error, path::PathBuf, thread::JoinHandle};

use stilra_ui::{Look, Rect, Rgba, Shapes, Text, TextEdit};
use stilra_wlclient::{
    LayerSurface, OutputId, Seat, Source,
    layer::{Anchor, KeyboardInteractivity, Layer},
    still::{Capture, Still},
};

use crate::{LayerViews, OutputModel, Size, folder_picker::FolderPicker};
use annotations::{Point, Tool};
use selection::Selection;
use topology::Topology;

mod annotations;
mod export;
mod input;
mod paint;
mod selection;
mod toolbar;
mod topology;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Run the capture editor with a destination and optional compositor topology.
///
/// ```no_run
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let folder = std::path::PathBuf::from("/tmp/screenshots");
/// stilra_app::screenshot::run(folder, std::env::args().skip(1))?;
/// # Ok(())
/// # }
/// ```
pub fn run(folder: PathBuf, args: impl IntoIterator<Item = String>) -> Result<()> {
    let launch = Topology::parse(args)?;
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
        let still = capture.output(output)?;
        let png = export::png(&still.pixels, still.size.width as usize, extent(still.size))?;
        export::write(&png, &folder)?;
        return Ok(());
    }

    let mut frames = BTreeMap::new();

    for name in names {
        let frame = capture.output(&name)?;
        frames.insert(name, frame);
    }

    let queue = source.handle();
    let look = Look::load();
    let mut editor = Editor {
        displays: LayerViews::bind(&globals, &queue)?,
        seat: Seat::<OutputId>::builder()
            .pointer()
            .keyboard()
            .bind(&globals, &queue)?,
        text: Text::from_look(&look),
        shapes: Shapes::default(),
        capture,
        frames,
        topology: launch,
        folder,
        look,
        mode: Mode::Region,
        tool: Tool::Select,
        color: toolbar::COLORS[0],
        width: 3,
        revision: 1,
        selection: None,
        pointer: None,
        focus: None,
        pending: None,
        context: None,
        picker: None,
        typing: None,
        clipboard: None,
        notice: None,
        closed: false,
    };

    source.roundtrip(&mut editor)?;

    while !editor.closed {
        let Some(()) = editor.update(&queue)? else {
            break;
        };

        source.blocking_dispatch(&mut editor)?;
        editor.apply_pending();
    }

    // Close the overlay before keeping the current clipboard offer alive.
    let clipboard = editor.clipboard.take();
    drop(editor.displays);
    source.connection().flush()?;
    drop(editor.capture);
    drop(source);

    if let Some(worker) = clipboard {
        let _ = worker.join();
    }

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
    revision: u64,
    pixels: Vec<u32>,
    previous: Vec<u32>,
}

impl OutputModel for Display {
    type History = ();

    fn reset(&mut self) {
        self.revision = 0;
        self.previous.clear();
    }
}

struct Editor {
    displays: LayerViews<Display>,
    capture: Capture,
    frames: BTreeMap<String, Still>,
    topology: Topology,
    seat: Seat<OutputId>,
    look: Look,
    text: Text,
    shapes: Shapes,
    folder: PathBuf,
    mode: Mode,
    tool: Tool,
    color: Rgba,
    width: i32,
    revision: u64,
    selection: Option<Selection>,
    pointer: Option<(OutputId, Point)>,
    focus: Option<usize>,
    pending: Option<Command>,
    context: Option<(OutputId, Point)>,
    picker: Option<FolderPicker>,
    typing: Option<TextEdit>,
    notice: Option<String>,
    clipboard: Option<JoinHandle<()>>,
    closed: bool,
}

enum Command {
    Window(OutputId, Rect, String, topology::Border),
    Copy,
    Save(PathBuf),
}

impl Editor {
    fn change(&mut self) {
        self.revision += 1;
    }

    fn update(
        &mut self,
        queue: &stilra_wlclient::wayland_client::QueueHandle<Self>,
    ) -> Result<Option<()>> {
        if self.displays.iter().next().is_none() {
            return Ok(None);
        }

        if let Some(selection) = &self.selection
            && self.displays.layer(selection.output).is_none()
        {
            return Ok(None);
        }

        let model = paint::Model {
            frames: &self.frames,
            topology: &self.topology,
            mode: self.mode,
            tool: self.tool,
            color: self.color,
            width: self.width,
            selection: self.selection.as_ref(),
            pointer: self.pointer,
            focus: self.focus,
            context: self.context,
            picker: self.picker.as_ref(),
            typing: self.typing.as_ref(),
            notice: self.notice.as_deref(),
        };

        self.displays.update(
            queue,
            |_| {
                LayerSurface::builder(Layer::Overlay)
                    .namespace("screenshot")
                    .anchor(Anchor::all())
                    .exclusive_zone(-1)
                    .keyboard(KeyboardInteractivity::Exclusive)
            },
            |output, display, mut view| -> Result<()> {
                display.bounds = extent(view.logical_size());

                if display.revision != self.revision {
                    let size = view.size();
                    let scale = view.scale();
                    let presented = view.paint(
                        |memory, _| {
                            display.pixels.resize(size.area(), 0);
                            model.draw(
                                output.id(),
                                output.name(),
                                display.bounds,
                                &mut display.pixels,
                                size,
                                scale,
                                &mut self.shapes,
                                &mut self.text,
                                &self.look,
                            );
                            let damage = paint::damage(&display.previous, &display.pixels, size);
                            memory.copy_pixels(0, &display.pixels);
                            std::mem::swap(&mut display.previous, &mut display.pixels);
                            (damage, false)
                        },
                        |_| {},
                    )?;

                    if presented {
                        display.revision = self.revision;
                    }
                }

                Ok(())
            },
        )?;

        Ok(Some(()))
    }

    fn bounds(&self, id: u32) -> Option<Rect> {
        self.displays
            .iter()
            .find(|(output, _)| *output == id)
            .map(|(_, view)| view.bounds)
    }

    fn apply_pending(&mut self) {
        let Some(command) = self.pending.take() else {
            return;
        };

        let result = match command {
            Command::Window(output, rect, id, border) => self.capture.window(&id).map(|still| {
                if let Some(bounds) = self.bounds(output) {
                    let mut selection = Selection::new(output, bounds);
                    selection.crop.set(rect);
                    selection.window = selection
                        .crop
                        .rect()
                        .map(|area| (area, border.surround(still)));
                    selection.confirmed = true;
                    self.selection = Some(selection);
                }
            }),
            Command::Copy => self.png().and_then(|png| {
                self.clipboard = Some(export::copy(png)?);
                self.notice = Some("PNG copied".into());
                Ok(())
            }),
            Command::Save(folder) => self.png().and_then(|png| {
                export::write(&png, &folder)?;
                self.closed = true;
                Ok(())
            }),
        };

        if let Err(error) = result {
            self.notice = Some(error.to_string());
        }

        self.change();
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

        let mut pixels = still.pixels.clone();
        selection
            .marks
            .render(&mut pixels, extent(still.size), &mut self.text);

        Ok(export::png(&pixels, still.size.width as usize, crop)?)
    }
}

fn extent(size: Size) -> Rect {
    Rect::new(0, 0, size.width as i32, size.height as i32)
}

crate::layer_views!(Editor, displays);
stilra_wlclient::delegate_seat!(Editor);
