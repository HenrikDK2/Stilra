//! Shared surface, input queue and event loop for menus and dialogs.

use crate::{Frost, FrostRegion, NamedView, PixelCanvas, Runtime, SolidProtocols, ViewRole};
use std::{ops::ControlFlow, os::fd::AsFd};
use stilra_sys::{event::Signals, peercred};
use stilra_ui::Shapes;
use stilra_wlclient::{
    Configure, KeyEvent, KeyMods, LayerHandler, OutputHandler, OutputId, Outputs, PointerEvent,
    Scale, ScaleHandler, Scaling, Seat, Size, Source, Window, XdgHandler,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    layer::{LayerBuilder, ZwlrLayerShellV1},
    wayland_client::{
        QueueHandle,
        protocol::{wl_compositor::WlCompositor, wl_seat::WlSeat, wl_shm::WlShm},
    },
    xdg::XdgWmBase,
};

pub type Result<T> = std::io::Result<T>;

stilra_wlclient::wayland_client::delegate_noop!(Overlay: ignore WpCursorShapeManagerV1);
stilra_wlclient::wayland_client::delegate_noop!(Overlay: ignore WpCursorShapeDeviceV1);

/// Highest versions bound.
const COMPOSITOR_VERSION: u32 = 4;
const SHELL_VERSION: u32 = 4;
const SEAT_VERSIONS: std::ops::RangeInclusive<u32> = 5..=8;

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
/// # fn example() -> std::io::Result<()> {
/// Overlay::menu("dismiss").run(&mut false, |_| (), (|closed, _, _| *closed = true,
///     |_, _, _, _| stilra_app::ui::interact::PointerHit::None),
///     |closed| if *closed { ControlFlow::Break(()) } else { ControlFlow::Continue(false) },
///     |_, _, _, _| {})?;
/// # Ok(()) }
/// ```
pub struct Overlay {
    background: u32,
    shm: WlShm,
    queue: QueueHandle<Self>,
    display: wayland_client::protocol::wl_display::WlDisplay,
    outputs: Outputs,
    seat: Seat<()>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    pointer_motion: Option<crate::pointer::Motion>,
    view: Option<NamedView<()>>,
    canvas: PixelCanvas,
    shapes: Shapes,
    frost: Frost,
    frost_region: FrostRegion,
    /// The compositor closed the surface.
    closed: bool,
    /// The dialog window is minimized or fully hidden.
    hidden: bool,
    input: Vec<Input>,
    modifiers: KeyMods,
    clipboard: Option<crate::text_field::Clipboard>,
    pasted: Option<crate::text_field::Paste>,
    activation: Option<activation::Protocol>,
    activation_reply: Option<String>,
    dialog: Option<WindowDialog>,
    placed: Option<place::Placed>,
}

stilra_wlclient::delegate_core!(Overlay);
stilra_wlclient::delegate_xdg!(Overlay);
stilra_wlclient::delegate_outputs!(Overlay);
stilra_wlclient::delegate_layer!(Overlay);
stilra_wlclient::delegate_seat!(Overlay);
stilra_wlclient::delegate_scaling!(Overlay);
crate::delegate_solid_overlay!(Overlay);
crate::delegate_frost!(Overlay);
crate::delegate_text_clipboard!(Overlay);

impl OutputHandler for Overlay {
    fn outputs(&mut self) -> &mut Outputs {
        &mut self.outputs
    }

    fn output_changed(&mut self, _: OutputId) {
        self.remeasure(None);
    }

    fn output_removed(&mut self, _: OutputId) {}
}

impl LayerHandler for Overlay {
    type Key = ();

    fn layer_configure(&mut self, _: (), size: Size) {
        if self.measured(size) {
            return;
        }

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

    fn scale_changed(&mut self, _: (), scale: Scale) {
        self.remeasure(Some(scale));
        self.invalidate();
    }
}

impl XdgHandler for Overlay {
    type Key = ();

    fn xdg_configure(&mut self, _: (), configure: Configure) {
        self.hidden = configure.states.contains(crate::wl::xdg::State::Suspended);

        if let (Some(view), Some(dialog)) = (&mut self.view, self.dialog) {
            view.configure(dialog.configured(configure.size, view.size()));
        }
    }

    fn xdg_close(&mut self, _: ()) {
        self.closed = true;
    }
}

impl Overlay {
    /// Whether `(x, y)` lies in the dialog's window drag region.
    pub(crate) fn in_drag(&self, x: f64, y: f64) -> bool {
        let size = self
            .view
            .as_ref()
            .map_or_else(Size::default, NamedView::size);

        self.dialog
            .is_some_and(|dialog| dialog.drag_at(size).contains(x as i32, y as i32))
    }
}

/// Connected window and its event sources.
pub(crate) struct OverlaySession<'a> {
    pub runtime: Runtime<'a, Overlay>,
    window: Overlay,
    _signals: Option<Signals>,
    compositor: Option<peercred::PeerProcess>,
    worker_wakes: Option<std::rc::Rc<stilra_sys::event::Poll>>,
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

mod activation;
mod clipboard;
mod draw;
mod menu;
mod place;
mod role;
mod seat;
pub use menu::{ActiveField, Menu, MenuExit, PointerPaint};
use role::{Role, WindowDialog};

impl Overlay {
    pub(crate) fn open<'a>(
        role: LayerBuilder<'_>,
        with_seat: bool,
        solid: Option<u32>,
    ) -> Result<OverlaySession<'a>> {
        Self::open_with_wake(Role::Layer(role), with_seat, solid, &[], false, false)
    }

    fn open_with_wake<'a>(
        role: Role<'_>,
        with_seat: bool,
        solid: Option<u32>,
        wake: &[std::os::fd::BorrowedFd<'a>],
        fractional: bool,
        clipboard: bool,
    ) -> Result<OverlaySession<'a>> {
        let signals = if wake.is_empty() {
            Some(Signals::new()?)
        } else {
            None
        };
        let (source, window) = Self::connect(role, with_seat, solid, fractional, clipboard)?;

        let compositor = if with_seat {
            peercred::PeerProcess::from_socket(source.as_fd())
                .inspect_err(|error| crate::log("overlay compositor tracking", error))
                .ok()
        } else {
            None
        };
        let mut runtime = Runtime::new(source)?;
        runtime.on_fonts_ready(Self::invalidate)?;

        if let Some(clipboard) = &window.clipboard {
            clipboard.watch(&mut runtime)?;
        }

        if let Some(signals) = &signals {
            runtime.on_readable(signals.termination.try_clone()?, |_, _| Ok(false))?;
        }

        let worker_wakes = if wake.is_empty() {
            None
        } else {
            let poll = std::rc::Rc::new(stilra_sys::event::Poll::new()?);
            for &fd in wake {
                poll.watch(fd, 0)?;
            }

            runtime.on_readable(poll.clone(), |_, _| Ok(true))?;
            Some(poll)
        };

        Ok(OverlaySession {
            runtime,
            window,
            _signals: signals,
            worker_wakes,
            compositor,
        })
    }

    /// Connects and opens an overlay on the compositor's focused output.
    fn connect(
        role: Role<'_>,
        with_seat: bool,
        solid: Option<u32>,
        fractional: bool,
        clipboard: bool,
    ) -> Result<(Source<Self>, Self)> {
        let (mut source, globals) = Source::<Self>::connect()?;
        let queue = source.handle();
        let compositor: WlCompositor = globals.bind(&queue, COMPOSITOR_VERSION)?;
        let mut app = Self {
            background: 0,
            shm: globals.bind(&queue, 1)?,
            queue: queue.clone(),
            display: source.connection().display(),
            outputs: Outputs::new(&globals, &queue),
            seat: Seat::<()>::builder().pointer().keyboard().repeat().build(),
            cursor_shapes: with_seat.then(|| globals.try_bind(&queue, 1)).flatten(),
            pointer_motion: with_seat.then(crate::pointer::Motion::new),
            view: None,
            canvas: PixelCanvas::default(),
            shapes: Shapes::default(),
            frost: Frost::bind(&globals, &compositor, &queue),
            frost_region: FrostRegion::default(),
            closed: false,
            hidden: false,
            input: Vec::new(),
            modifiers: KeyMods::NONE,
            clipboard: None,
            pasted: None,
            activation: None,
            activation_reply: None,
            dialog: None,
            placed: None,
        };

        if with_seat {
            let seat: WlSeat = globals.bind_range(&queue, SEAT_VERSIONS)?;

            if clipboard {
                app.clipboard = crate::text_field::Clipboard::bind(&globals, &queue, &seat)?;
                app.activation = activation::Protocol::bind(&globals, &queue);
            }

            app.seat.attach(seat);
            app.seat.bind_pinch(&globals, &queue);
        }

        // Request keyboard and pointer devices before the surface takes focus.
        // Their setup events precede configure on the same connection.
        if with_seat {
            source.roundtrip(&mut app)?;
        }

        let role = match role {
            Role::Layer(role) => {
                let shell: ZwlrLayerShellV1 = globals.bind(&queue, SHELL_VERSION)?;
                ViewRole::from(role.build(&compositor, &shell, &queue, ()))
            }
            Role::Proportional(place) => {
                let shell: ZwlrLayerShellV1 = globals.bind(&queue, SHELL_VERSION)?;
                ViewRole::from(app.place_top(place, (&compositor, &shell), &queue))
            }
            Role::Dialog {
                name,
                title,
                dialog,
            } => {
                let shell: XdgWmBase =
                    globals.bind_range(&queue, stilra_app_surfaces::xdg_wm_base_versions())?;
                app.dialog = Some(dialog);
                let builder = Window::builder().app_id(name).title(title);
                let builder = match dialog.min {
                    Some(min) => builder.min_size(min),
                    None => builder.fixed_size(dialog.size),
                };
                ViewRole::from(builder.build(&compositor, &shell, &queue, ()))
            }
        };

        let scaling = if fractional {
            Scaling::bind(&globals, &queue)
        } else {
            Scaling::default()
        };
        let mut view = NamedView::new((), role, &scaling, &queue);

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
}
