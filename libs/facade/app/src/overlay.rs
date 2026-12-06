//! One layer-shell overlay window with an input queue: the Wayland side shared by the
//! indicator popup and the power menu.

use std::error::Error;

use crate::{Frost, FrostRegion, NamedView, PixelCanvas, RegionBackdrop, Runtime, SolidProtocols};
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
    frost: Frost,
    frost_region: FrostRegion,
    /// The compositor closed the surface.
    closed: bool,
    input: Vec<Input>,
    clipboard: Option<crate::text_field::Clipboard>,
    pasted: Option<crate::text_field::Paste>,
}

stilra_wlclient::delegate_core!(Overlay);
stilra_wlclient::delegate_outputs!(Overlay);
stilra_wlclient::delegate_layer!(Overlay);
stilra_wlclient::delegate_seat!(Overlay);
stilra_wlclient::delegate_scaling!(Overlay);
crate::delegate_solid_overlay!(Overlay);
crate::delegate_frost!(Overlay);
crate::delegate_text_clipboard!(Overlay);

impl crate::text_field::ClipboardClient for Overlay {
    fn text_clipboard(&mut self) -> Option<&mut crate::text_field::Clipboard> {
        self.clipboard.as_mut()
    }

    fn text_paste(&mut self, paste: crate::text_field::Paste) {
        self.pasted = Some(paste);
    }
}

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
    _signals: Option<Signals>,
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

mod menu;
pub use menu::Menu;

impl Overlay {
    pub(crate) fn open<'a>(
        role: LayerBuilder<'_>,
        with_seat: bool,
        solid: Option<u32>,
    ) -> Result<OverlaySession<'a>> {
        Self::open_with_wake(role, with_seat, solid, None, false, false)
    }

    fn open_with_wake<'a>(
        role: LayerBuilder<'_>,
        with_seat: bool,
        solid: Option<u32>,
        wake: Option<std::os::fd::BorrowedFd<'a>>,
        fractional: bool,
        clipboard: bool,
    ) -> Result<OverlaySession<'a>> {
        let signals = if wake.is_none() {
            Some(Signals::new()?)
        } else {
            None
        };
        let (source, window) = Self::connect(role, with_seat, solid, fractional, clipboard)?;

        let compositor_pid = if with_seat {
            peercred::peer_credentials(source.as_fd())
                .ok()
                .map(|peer| peer.pid)
        } else {
            None
        };
        let mut runtime = Runtime::new(source)?;

        if let Some(clipboard) = &window.clipboard {
            clipboard.watch(&mut runtime)?;
        }

        if let Some(signals) = &signals {
            runtime.on_readable(signals.termination.try_clone()?, |_, _| Ok(false))?;
        }

        if let Some(fd) = wake {
            runtime.on_readable(fd, |_, _| Ok(true))?;
        }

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
        fractional: bool,
        clipboard: bool,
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
            frost: Frost::bind(&globals, &compositor, &queue),
            frost_region: FrostRegion::default(),
            closed: false,
            input: Vec::new(),
            clipboard: None,
            pasted: None,
        };

        if with_seat {
            let seat: WlSeat = globals.bind(&queue, SEAT_VERSION)?;

            if clipboard {
                app.clipboard = crate::text_field::Clipboard::bind(&globals, &queue, &seat)?;
            }

            app.seat.attach(seat);
        }

        // Request keyboard and pointer devices before the layer takes focus.
        // Their setup events precede configure on the same connection.
        if with_seat {
            source.roundtrip(&mut app)?;
        }

        let layer = role.build(&compositor, &shell, &queue, ());

        let scaling = if fractional {
            Scaling::bind(&globals, &queue)
        } else {
            Scaling::default()
        };
        let mut view = NamedView::new((), layer, &scaling, &queue);

        if fractional {
            view.ceil_buffer();
        }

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
        let frost = &self.frost;
        let frost_region = &mut self.frost_region;
        let shapes = &mut self.shapes;
        let queue = &self.queue;

        if let Some(bounds) = bounds {
            let surface = stilra_ui::Rect::new(0, 0, logical.0, logical.1);
            let bounds = bounds.intersection(surface);
            let backdrop = RegionBackdrop {
                region: bounds,
                color: self.background,
            };

            let (surface, origin) = view.region_surface(backdrop);
            let surface = surface.clone();
            view.paint_region(&self.shm, queue, &mut self.canvas, backdrop, |pixels| {
                shapes.begin_frost(frost.supported());
                paint(&mut Painter::in_region(pixels, bounds, scale, shapes), size);
                frost.stage(frost_region, &surface, queue, shapes.frost_shapes(), origin);
            })?;
            return Ok(());
        }

        let surface = view.surface().clone();
        view.paint(&self.shm, queue, |physical, memory| {
            self.canvas.paint(physical, memory, |pixels| {
                shapes.begin_frost(frost.supported());
                pixels.fill(self.background);
                paint(
                    &mut Painter::in_buffer(
                        pixels,
                        logical,
                        (physical.width, physical.height),
                        scale,
                        shapes,
                    ),
                    size,
                );
                frost.stage(frost_region, &surface, queue, shapes.frost_shapes(), (0, 0));
            });
        })?;

        Ok(())
    }
}
