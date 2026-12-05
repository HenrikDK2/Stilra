//! One layer-shell overlay window with an input queue: the Wayland side shared by the
//! indicator popup and the power menu.

use std::error::Error;

use stilra_ui::{Painter, Shapes};
use stilra_wlclient::{
    KeyEvent, LayerHandler, LayerSurface, OutputHandler, OutputId, Outputs, PointerEvent, Seat,
    SeatHandler, Size, SlotRing, Source,
    layer::{Anchor, KeyboardInteractivity, Layer, ZwlrLayerShellV1},
    wayland_client::{
        Proxy, QueueHandle,
        protocol::{
            wl_compositor::WlCompositor,
            wl_seat::WlSeat,
            wl_shm::{Format, WlShm},
            wl_surface::WlSurface,
        },
    },
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Highest versions bound.
const COMPOSITOR_VERSION: u32 = 4;
const SHELL_VERSION: u32 = 4;
const SEAT_VERSION: u32 = 5;

/// Surface versions with `set_buffer_scale` and `damage_buffer`.
const SURFACE_VERSION_SCALE: u32 = 3;
const SURFACE_VERSION_DAMAGE_BUFFER: u32 = 4;

/// Input that arrived since the last `take_input`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Key(KeyEvent),
    Pointer(PointerEvent),
}

/// How the overlay window is created.
pub struct Window {
    pub namespace: &'static str,
    pub anchor: Anchor,
    /// Logical size; zero in an axis stretches to the anchored edges.
    pub size: Size,
    /// Distance from the bottom edge when anchored there.
    pub bottom_margin: i32,
    pub keyboard: KeyboardInteractivity,
    /// Pointer input falls through to the windows below.
    pub passthrough: bool,
}

pub struct App {
    compositor: WlCompositor,
    shell: ZwlrLayerShellV1,
    shm: WlShm,
    pub outputs: Outputs,
    pub seat: Seat<()>,
    layer: Option<LayerSurface>,
    ring: SlotRing,
    pixels: Vec<u32>,
    shapes: Shapes,
    /// Logical size from the last configure; empty until then.
    pub size: Size,
    /// The compositor closed the surface.
    pub closed: bool,
    input: Vec<Input>,
}

stilra_wlclient::delegate_core!(App);
stilra_wlclient::delegate_outputs!(App);
stilra_wlclient::delegate_layer!(App);
stilra_wlclient::delegate_seat!(App);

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
        self.size = size;
    }

    fn layer_closed(&mut self, _: ()) {
        self.closed = true;
    }
}

impl SeatHandler for App {
    type Key = ();

    fn seat(&mut self) -> &mut Seat<()> {
        &mut self.seat
    }

    fn focus_key(&self, surface: &WlSurface) -> Option<()> {
        (self.layer.as_ref()?.surface() == surface).then_some(())
    }

    fn pointer_event(&mut self, _: (), event: PointerEvent) {
        self.input.push(Input::Pointer(event));
    }

    fn key_event(&mut self, _: (), event: KeyEvent) {
        self.input.push(Input::Key(event));
    }
}

impl App {
    /// Connects, binds globals and waits until outputs and the seat are known.
    pub fn connect(with_seat: bool) -> Result<(Source<Self>, Self)> {
        let (mut source, globals) = Source::<Self>::connect()?;
        let queue = source.handle();
        let mut app = Self {
            compositor: globals.bind(&queue, COMPOSITOR_VERSION)?,
            shell: globals.bind(&queue, SHELL_VERSION)?,
            shm: globals.bind(&queue, 1)?,
            outputs: Outputs::new(&globals, &queue),
            seat: Seat::<()>::builder().pointer().keyboard().repeat().build(),
            layer: None,
            ring: SlotRing::new(Format::Argb8888),
            pixels: Vec::new(),
            shapes: Shapes::default(),
            size: Size::default(),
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

        Ok((source, app))
    }

    /// Creates the overlay surface; a configure follows.
    pub fn open(&mut self, queue: &QueueHandle<Self>, window: &Window) {
        // No output: the compositor picks the focused one.
        let mut builder = LayerSurface::builder(Layer::Overlay)
            .namespace(window.namespace)
            .anchor(window.anchor)
            .size(window.size)
            .exclusive_zone(-1)
            .keyboard(window.keyboard);

        if window.bottom_margin > 0 {
            builder = builder.margin(0, 0, window.bottom_margin, 0);
        }

        if window.passthrough {
            builder = builder.input_passthrough();
        }

        self.layer = Some(builder.build(&self.compositor, &self.shell, queue, ()));
    }

    /// Input events since the last call, oldest first.
    pub fn take_input(&mut self) -> Vec<Input> {
        std::mem::take(&mut self.input)
    }

    /// Output scale for new buffers: the largest scale of any output.
    pub fn scale(&self) -> i32 {
        self.outputs
            .iter()
            .map(|output| output.scale())
            .max()
            .unwrap_or(1)
            .max(1)
    }

    /// Paints one frame and commits it. `Ok(false)` when the window is not configured yet or
    /// both buffers are still held by the compositor: call again after the next dispatch.
    pub fn draw(
        &mut self,
        queue: &QueueHandle<Self>,
        paint: impl FnOnce(&mut Painter, Size),
    ) -> Result<bool> {
        let (Some(layer), false) = (&self.layer, self.size.is_empty()) else {
            return Ok(false);
        };

        let scale = self.scale();
        let buffer_size = self.size.scaled(scale as u32);
        let Some(slot) = self.ring.acquire(&self.shm, queue, buffer_size)? else {
            return Ok(false);
        };

        self.pixels.clear();
        self.pixels.resize(buffer_size.area(), 0);

        let logical = (self.size.width as i32, self.size.height as i32);
        let mut painter = Painter::new(&mut self.pixels, logical, scale, &mut self.shapes);
        paint(&mut painter, self.size);
        slot.memory().copy_pixels(0, &self.pixels);

        let surface = layer.surface();

        if surface.version() >= SURFACE_VERSION_SCALE {
            surface.set_buffer_scale(scale);
        }

        slot.attach(surface);

        if surface.version() >= SURFACE_VERSION_DAMAGE_BUFFER {
            surface.damage_buffer(0, 0, buffer_size.width as i32, buffer_size.height as i32);
        } else {
            surface.damage(0, 0, self.size.width as i32, self.size.height as i32);
        }

        surface.commit();

        Ok(true)
    }
}
