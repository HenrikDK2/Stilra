//! One layer-shell overlay window with an input queue: the Wayland side shared by the
//! indicator popup and the power menu.

use std::error::Error;

use stilra_app::{NamedView, PixelCanvas};
use stilra_ui::{Painter, Shapes};
use stilra_wlclient::{
    KeyEvent, LayerHandler, OutputHandler, OutputId, Outputs, PointerEvent, Scale, ScaleHandler,
    Scaling, Seat, SeatHandler, Size, Source,
    layer::{LayerBuilder, ZwlrLayerShellV1},
    wayland_client::{
        QueueHandle,
        protocol::{
            wl_compositor::WlCompositor, wl_seat::WlSeat, wl_shm::WlShm, wl_surface::WlSurface,
        },
    },
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Highest versions bound.
const COMPOSITOR_VERSION: u32 = 4;
const SHELL_VERSION: u32 = 4;
const SEAT_VERSION: u32 = 5;

/// Input that arrived since the last `take_input`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Key(KeyEvent),
    Pointer(PointerEvent),
}

pub struct App {
    shm: WlShm,
    queue: QueueHandle<Self>,
    outputs: Outputs,
    pub seat: Seat<()>,
    view: Option<NamedView<()>>,
    canvas: PixelCanvas,
    shapes: Shapes,
    /// The compositor closed the surface.
    pub closed: bool,
    input: Vec<Input>,
}

stilra_wlclient::delegate_core!(App);
stilra_wlclient::delegate_outputs!(App);
stilra_wlclient::delegate_layer!(App);
stilra_wlclient::delegate_seat!(App);
stilra_wlclient::delegate_scaling!(App);

impl OutputHandler for App {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: OutputId) {}

    fn output_removed(&mut self, _: OutputId) {}
}

impl LayerHandler for App {
    type Key = ();

    fn layer_configure(&mut self, _: (), size: Size) {
        if let Some(view) = &mut self.view {
            view.configure(size);
        }
    }

    fn layer_closed(&mut self, _: ()) {
        self.closed = true;
    }
}

impl ScaleHandler for App {
    type Key = ();

    fn scale_changed(&mut self, _: (), _: Scale) {
        self.invalidate();
    }
}

impl SeatHandler for App {
    type Key = ();

    fn seat(&mut self) -> &mut Seat<()> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<()> {
        self.view.as_ref()?.hit(surface)
    }

    fn pointer_event(&mut self, _: (), event: PointerEvent) {
        self.input.push(Input::Pointer(event));
    }

    fn key_event(&mut self, _: (), event: KeyEvent) {
        self.input.push(Input::Key(event));
    }
}

impl App {
    /// Connects and opens an overlay on the compositor's focused output.
    pub fn connect(role: LayerBuilder<'_>, with_seat: bool) -> Result<(Source<Self>, Self)> {
        let (mut source, globals) = Source::<Self>::connect()?;
        let queue = source.handle();
        let compositor: WlCompositor = globals.bind(&queue, COMPOSITOR_VERSION)?;
        let shell: ZwlrLayerShellV1 = globals.bind(&queue, SHELL_VERSION)?;
        let mut app = Self {
            shm: globals.bind(&queue, 1)?,
            queue: queue.clone(),
            outputs: Outputs::new(&globals, &queue),
            seat: Seat::<()>::builder().pointer().keyboard().repeat().build(),
            view: None,
            canvas: PixelCanvas::default(),
            shapes: Shapes::default(),
            closed: false,
            input: Vec::new(),
        };

        if with_seat {
            let seat: WlSeat = globals.bind(&queue, SEAT_VERSION)?;
            app.seat.attach(seat);
        }

        // Globals first, then the outputs and seat capabilities they announce.
        source.roundtrip(&mut app)?;
        source.roundtrip(&mut app)?;
        let layer = role.build(&compositor, &shell, &queue, ());
        // The OSD scales at the largest integer scale of the known outputs.
        app.view = Some(NamedView::new((), layer, &Scaling::default(), &queue));

        Ok((source, app))
    }

    pub fn size(&self) -> Size {
        self.view
            .as_ref()
            .map_or_else(Size::default, NamedView::size)
    }

    pub fn invalidate(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Input events since the last call, oldest first.
    pub fn take_input(&mut self) -> Vec<Input> {
        std::mem::take(&mut self.input)
    }

    /// Paints the dirty overlay once the compositor has released a slot.
    pub fn draw(&mut self, paint: impl FnOnce(&mut Painter, Size)) -> Result<()> {
        let Some(view) = self.view.as_mut().filter(|view| view.pending()) else {
            return Ok(());
        };

        let fallback = self
            .outputs
            .iter()
            .map(|output| output.scale())
            .max()
            .unwrap_or(1);
        view.set_fallback(Scale::from_integer(fallback));
        let scale = view.scale();
        let size = view.size();
        let logical = (size.width as i32, size.height as i32);
        view.paint(&self.shm, &self.queue, |physical, memory| {
            self.canvas.paint(physical, memory, |pixels| {
                pixels.fill(0);
                paint(
                    &mut Painter::new(pixels, logical, scale, &mut self.shapes),
                    size,
                );
            });
        })?;

        Ok(())
    }
}
