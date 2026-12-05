//! One layer-shell overlay window with an input queue: the Wayland side shared by the
//! indicator popup and the power menu.

use std::error::Error;

use crate::{NamedView, PixelCanvas, RegionBackdrop, Runtime, SolidProtocols};
use std::{ops::ControlFlow, os::fd::AsFd};
use stilra_sys::{event::Signals, peercred};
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

/// Input for the menu callback.
///
/// ```ignore
/// if let Input::Key(event) = input { menu.key(event); }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Key(KeyEvent),
    Pointer(PointerEvent),
}

/// A fullscreen keyboard menu over a retained, scaled layer surface.
///
/// ```no_run
/// # use stilra_app::overlay::Overlay;
/// # use std::ops::ControlFlow;
/// # fn example() -> Result<(), Box<dyn std::error::Error>> {
/// Overlay::menu("dismiss").run(&mut false, |_| (), |closed, _, _| *closed = true,
///     |closed| if *closed { ControlFlow::Break(()) } else { ControlFlow::Continue(false) },
///     |_, _, _| {})?;
/// # Ok(()) }
/// ```
pub struct Overlay {
    background: u32,
    shm: WlShm,
    queue: QueueHandle<Self>,
    outputs: Outputs,
    seat: Seat<()>,
    view: Option<NamedView<()>>,
    canvas: PixelCanvas,
    shapes: Shapes,
    /// The compositor closed the surface.
    closed: bool,
    input: Vec<Input>,
}

stilra_wlclient::delegate_core!(Overlay);
stilra_wlclient::delegate_outputs!(Overlay);
stilra_wlclient::delegate_layer!(Overlay);
stilra_wlclient::delegate_seat!(Overlay);
stilra_wlclient::delegate_scaling!(Overlay);
crate::delegate_solid_overlay!(Overlay);

impl OutputHandler for Overlay {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: OutputId) {}

    fn output_removed(&mut self, _: OutputId) {}
}

impl LayerHandler for Overlay {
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

impl ScaleHandler for Overlay {
    type Key = ();

    fn scale_changed(&mut self, _: (), _: Scale) {
        self.invalidate();
    }
}

impl SeatHandler for Overlay {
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

/// Connected window and its event sources.
pub(crate) struct OverlaySession<'a> {
    pub runtime: Runtime<'a, Overlay>,
    window: Overlay,
    _signals: Signals,
    pub compositor_pid: Option<u32>,
}

impl OverlaySession<'_> {
    pub fn run(
        mut self,
        mut update: impl FnMut(&mut Overlay) -> Result<ControlFlow<(), Option<u64>>>,
    ) -> Result<()> {
        self.runtime.run_until(&mut self.window, |window| {
            if window.closed {
                return Ok(ControlFlow::Break(()));
            }

            stilra_wlclient::seat::dispatch_repeats(window, stilra_wlclient::monotonic_ns());
            Ok(update(window)?.map_continue(|deadline| {
                deadline.into_iter().chain(window.seat.next_repeat()).min()
            }))
        })
    }
}

impl Overlay {
    /// Configure a fullscreen keyboard menu with a transparent background.
    pub fn menu(name: &str) -> Menu<'_> {
        Menu {
            name,
            background: |_| stilra_ui::Rgba::TRANSPARENT,
            bounds: None,
        }
    }
}

/// Fullscreen menu presentation.
///
/// ```
/// use stilra_app::overlay::Overlay;
/// let menu = Overlay::menu("actions").background(|theme| theme.overlay_scrim);
/// ```
pub struct Menu<'a> {
    name: &'a str,
    background: fn(&stilra_ui::Theme) -> stilra_ui::Rgba,
    bounds: Option<fn(Size) -> stilra_ui::Rect>,
}

impl Menu<'_> {
    pub fn background(mut self, color: fn(&stilra_ui::Theme) -> stilra_ui::Rgba) -> Self {
        self.background = color;
        self
    }

    /// Bounds of all menu content over its uniform background.
    ///
    /// ```
    /// use stilra_app::overlay::Overlay;
    /// use stilra_ui::Rect;
    /// let menu = Overlay::menu("actions").bounds(|_| Rect::new(0, 0, 320, 240));
    /// ```
    pub fn bounds(mut self, bounds: fn(Size) -> stilra_ui::Rect) -> Self {
        self.bounds = Some(bounds);
        self
    }

    /// Return the compositor pid after the menu closes.
    pub fn run<M, L>(
        self,
        model: &mut M,
        layout: impl Fn(Size) -> L,
        mut input: impl FnMut(&mut M, Input, &L),
        mut update: impl FnMut(&mut M) -> ControlFlow<(), bool>,
        mut paint: impl FnMut(&M, &mut stilra_ui::Brush, &L),
    ) -> Result<Option<u32>> {
        use stilra_wlclient::{
            LayerSurface,
            layer::{Anchor, KeyboardInteractivity, Layer},
        };
        let role = LayerSurface::builder(Layer::Overlay)
            .namespace(self.name)
            .anchor(Anchor::all())
            .exclusive_zone(-1)
            .keyboard(KeyboardInteractivity::Exclusive);
        let look = stilra_ui::Look::load();
        let background = (self.background)(&look.theme).premultiplied_argb();
        let mut session = Overlay::open(role, true, self.bounds.map(|_| background))?;
        session.window.background = background;
        let pid = session.compositor_pid;
        let mut text = stilra_ui::Text::from_look(&look);
        session.run(|window| {
            let layout = layout(window.size());

            for event in window.input.drain(..) {
                input(model, event, &layout);
            }

            match update(model) {
                ControlFlow::Break(()) => return Ok(ControlFlow::Break(())),
                ControlFlow::Continue(true) => window.invalidate(),
                ControlFlow::Continue(false) => {}
            }

            let bounds = self.bounds.map(|bounds| bounds(window.size()));
            window.draw_region(bounds, |painter, _| {
                paint(
                    model,
                    &mut stilra_ui::Brush::new(painter, &mut text, &look.theme),
                    &layout,
                )
            })?;
            Ok(ControlFlow::Continue(None))
        })?;
        Ok(pid)
    }
}

impl Overlay {
    pub(crate) fn open<'a>(
        role: LayerBuilder<'_>,
        with_seat: bool,
        solid: Option<u32>,
    ) -> Result<OverlaySession<'a>> {
        let signals = Signals::new()?;
        let (source, window) = Self::connect(role, with_seat, solid)?;

        let compositor_pid = if with_seat {
            peercred::peer_credentials(source.as_fd())
                .ok()
                .map(|peer| peer.pid)
        } else {
            None
        };
        let mut runtime = Runtime::new(source)?;
        runtime.on_readable(signals.termination.try_clone()?, |_, _| Ok(false))?;

        Ok(OverlaySession {
            runtime,
            window,
            _signals: signals,
            compositor_pid,
        })
    }

    /// Connects and opens an overlay on the compositor's focused output.
    fn connect(
        role: LayerBuilder<'_>,
        with_seat: bool,
        solid: Option<u32>,
    ) -> Result<(Source<Self>, Self)> {
        let (mut source, globals) = Source::<Self>::connect()?;
        let queue = source.handle();
        let compositor: WlCompositor = globals.bind(&queue, COMPOSITOR_VERSION)?;
        let shell: ZwlrLayerShellV1 = globals.bind(&queue, SHELL_VERSION)?;
        let mut app = Self {
            background: 0,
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

        // Request keyboard and pointer devices before the layer takes focus.
        // Their setup events precede configure on the same connection.
        if with_seat {
            source.roundtrip(&mut app)?;
        }

        let layer = role.build(&compositor, &shell, &queue, ());
        // The OSD scales at the largest integer scale of the known outputs.
        let view = NamedView::new((), layer, &Scaling::default(), &queue);
        app.view = Some(if let Some(color) = solid {
            let protocols = SolidProtocols::bind(&globals, &queue);
            view.with_solid_backdrop(&protocols, &compositor, color, &queue)
        } else {
            view
        });

        Ok((source, app))
    }

    fn size(&self) -> Size {
        self.view
            .as_ref()
            .map_or_else(Size::default, NamedView::size)
    }

    pub(crate) fn invalidate(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    /// Paints the dirty overlay once the compositor has released a slot.
    pub(crate) fn draw(&mut self, paint: impl FnOnce(&mut Painter, Size)) -> Result<()> {
        self.draw_region(None, paint)
    }

    fn draw_region(
        &mut self,
        bounds: Option<stilra_ui::Rect>,
        paint: impl FnOnce(&mut Painter, Size),
    ) -> Result<()> {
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

        if let Some(bounds) = bounds {
            let surface = stilra_ui::Rect::new(0, 0, logical.0, logical.1);
            let bounds = bounds.intersection(surface);
            view.paint_region(
                &self.shm,
                &self.queue,
                &mut self.canvas,
                RegionBackdrop {
                    region: bounds,
                    color: self.background,
                },
                |pixels| {
                    paint(
                        &mut Painter::in_region(pixels, bounds, scale, &mut self.shapes),
                        size,
                    );
                },
            )?;
            return Ok(());
        }

        view.paint(&self.shm, &self.queue, |physical, memory| {
            self.canvas.paint(physical, memory, |pixels| {
                pixels.fill(self.background);
                paint(
                    &mut Painter::new(pixels, logical, scale, &mut self.shapes),
                    size,
                );
            });
        })?;

        Ok(())
    }
}
