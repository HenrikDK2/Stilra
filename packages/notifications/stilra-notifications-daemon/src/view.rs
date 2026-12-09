use crate::{
    Result,
    config::Config,
    motion::{Edge, Motion},
    service::Service,
    toast::{Card, Command, Stack},
};

use stilra_wlclient::{FrameClock, monotonic_ns};

#[path = "view_handlers.rs"]
mod handlers;
#[path = "view_layout.rs"]
mod layout_impl;

/// Whether card transitions are running and frames are being paced.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pace {
    Idle,
    Running,
}

impl Pace {
    fn of(running: bool) -> Self {
        if running { Self::Running } else { Self::Idle }
    }
}

/// Repaint cadence of the remaining-time bar; the only wakeups once cards settle.
pub const TICK_NS: u64 = 250_000_000;
/// A frame callback that has not fired by now is presumed lost.
const FRAME_TIMEOUT_NS: u64 = 120_000_000;

use stilra_app::{Frost, FrostRegion, NamedView, PixelCanvas};
use stilra_panel_protocol::panel::wm_panel_v1::{self, WmPanelV1};
use stilra_ui::{
    Rect, Scale, Shapes, Text, TextEdit,
    interact::{Focus, Interact},
    widgets::Widgets,
};

use stilra_wlclient::{
    Globals, LayerHandler, LayerSurface, OutputHandler, Outputs, ScaleHandler, Scaling, Seat, Size,
    cursor_shapes::{
        wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
        wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
    },
    layer::{Anchor, KeyboardInteractivity, Layer, ZwlrLayerShellV1, ZwlrLayerSurfaceV1},
};

use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm},
};

pub struct State {
    pub config: Option<Config>,
    pub changed: bool,
    pub privacy: bool,
    pub command: Option<Command>,
    pub seat: Seat<u32>,
    /// Painted and hit-tested cards at their animated positions.
    pub stack: Stack,
    base: Stack,
    motion: Motion<Card>,
    clock: FrameClock,
    animating: Pace,
    surface_height: i32,
    last_frame: u64,
    last_tick: u64,
    pub pointer: Interact,
    pub focus: Focus,
    pub reply: Option<u32>,
    /// Extra popups revealed by clicking "+N more", beyond `visible-count`.
    pub revealed: usize,
    pub edit: TextEdit,
    pub pointer_inside: bool,
    pub view: Option<NamedView<u32>>,
    role: Option<ZwlrLayerSurfaceV1>,
    _panel: Option<WmPanelV1>,
    outputs: Outputs,
    compositor: WlCompositor,
    shm: WlShm,
    shell: ZwlrLayerShellV1,
    scaling: Scaling,
    frost: Frost,
    frost_region: FrostRegion,
    text: Text,
    shapes: Shapes,
    canvas: PixelCanvas,
    placement: Option<(u32, Anchor, i32, Size)>,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    queue: QueueHandle<Self>,
}

delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);

impl State {
    pub fn new(globals: &Globals, queue: &QueueHandle<Self>) -> Result<Self> {
        let compositor = globals.bind(queue, 6)?;
        let panel = globals.try_bind(queue, 7);

        Ok(Self {
            config: None,
            changed: true,
            privacy: false,
            command: None,
            seat: Seat::<u32>::builder()
                .pointer()
                .keyboard()
                .bind(globals, queue)
                .unwrap_or_default(),
            stack: Stack::default(),
            base: Stack::default(),
            motion: Motion::new(Edge::Right),
            clock: FrameClock::new(),
            animating: Pace::Idle,
            surface_height: 0,
            last_frame: 0,
            last_tick: 0,
            pointer: Interact::default(),
            focus: Focus::default(),
            reply: None,
            revealed: 0,
            edit: TextEdit::default(),
            pointer_inside: false,
            view: None,
            role: None,
            _panel: panel,
            outputs: Outputs::new(globals, queue),
            frost: Frost::bind(globals, &compositor, queue),
            compositor,
            shm: globals.bind(queue, 1)?,
            shell: globals.bind(queue, 4)?,
            scaling: Scaling::bind(globals, queue),
            frost_region: FrostRegion::default(),
            text: Text::new("Inter", "monospace"),
            shapes: Shapes::default(),
            canvas: PixelCanvas::default(),
            placement: None,
            cursor_shapes: globals.try_bind(queue, 1),
            queue: queue.clone(),
        })
    }

    pub fn interacting(&self) -> bool {
        // Pointer over a card, a Tab-focused control, or typing a reply. Keyboard
        // focus alone (left behind by a click) must not pin the popups.
        self.pointer_inside || self.reply.is_some() || self.focus.current().is_some()
    }

    /// Next monotonic wakeup this view needs: frame fallback while animating or
    /// the remaining-time tick while a timer counts down; none once settled.
    pub fn wake(&self, counting: bool) -> Option<u64> {
        if self.animating == Pace::Running {
            Some(self.last_frame + FRAME_TIMEOUT_NS)
        } else {
            counting.then_some(self.last_tick + TICK_NS)
        }
    }

    /// Show the pointer cursor over toast buttons and the default cursor elsewhere.
    pub fn update_cursor(&mut self, target: Option<usize>) {
        let button = target
            .and_then(|index| self.stack.targets.get(index))
            .is_some_and(|target| target.label.is_some());
        let shape = if button {
            Shape::Pointer
        } else {
            Shape::Default
        };
        self.seat
            .set_pointer_cursor(self.cursor_shapes.as_ref(), &self.queue, shape);
    }

    /// Pick up reduced-motion and speed changes after a config reload.
    pub fn refresh_motion(&mut self) {
        self.motion.refresh();
    }

    pub fn repaint(&mut self) {
        if let Some(view) = &mut self.view {
            view.invalidate();
        }
    }

    fn hide(&mut self) {
        self.view = None;
        self.role = None;
        self.placement = None;
        self.pointer = Interact::default();
        self.focus = Focus::default();
        self.pointer_inside = false;
        self.reply = None;
        self.edit.clear();
        self.frost_region = FrostRegion::default();
        // Toasts are hidden most of the time: drop the paint buffer, card
        // layout and shape masks, then return the freed heap to the kernel.
        self.canvas = PixelCanvas::default();
        self.stack = Stack::default();
        self.base = Stack::default();
        self.animating = Pace::Idle;
        self.surface_height = 0;
        self.clock.reset();
        self.shapes = Shapes::default();
        stilra_sys::memory::release_unused_heap();
    }

    pub fn update(&mut self, service: &Service, queue: &QueueHandle<Self>) -> Result<Option<u64>> {
        let history = service.server.history();
        let now = monotonic_ns();
        let ticking = service.config.progress_bar && history.counting();

        if service.config.backend.is_some()
            || (history.toasts().next().is_none() && !self.motion.active(now))
        {
            if self.view.is_some() {
                self.hide();
                self.motion = Motion::new(self.motion.edge);
            }

            return Ok(None);
        }

        let mut relayout = std::mem::take(&mut self.changed);

        if self.animating == Pace::Running && !self.motion.active(now) {
            // Settled: shrink the surface to the final stack once.
            self.animating = Pace::Idle;
            relayout = true;
        }

        if relayout {
            self.layout(service, queue, now);
        }

        self.animating = Pace::of(self.motion.active(now));

        if self.animating == Pace::Running && now.saturating_sub(self.last_frame) > FRAME_TIMEOUT_NS
        {
            self.clock.reset();
        }

        if relayout || (self.animating == Pace::Running && self.clock.ready()) {
            self.compose(now);
            self.repaint();
        } else if ticking && now.saturating_sub(self.last_tick) >= TICK_NS {
            self.last_tick = now;
            self.repaint();
        }

        let animating = self.animating == Pace::Running;
        let Some(view) = &mut self.view else {
            return Ok(None);
        };

        let surface = view.surface().clone();
        let scale = view.scale();
        let size = view.size();
        let clock = &mut self.clock;
        let drawn = &mut self.last_frame;
        view.paint(&self.shm, queue, |physical, buffer| {
            if animating {
                clock.request(&surface, queue);
            }

            *drawn = now;
            let stride = physical.width as usize;
            self.canvas.paint(physical, buffer, |pixels| {
                self.frost.paint(
                    (&mut self.frost_region, &surface, queue),
                    &mut self.shapes,
                    true,
                    |shapes| {
                        pixels.fill(0);
                        let area = Rect::new(0, 0, size.width as i32, size.height as i32);
                        Widgets::new(&mut self.text, &service.config.theme, shapes).draw(
                            pixels,
                            area,
                            scale,
                            |brush| {
                                self.stack.paint(
                                    brush,
                                    history,
                                    &self.pointer,
                                    &self.focus,
                                    &self.edit,
                                );
                            },
                        );
                        self.stack.fade(pixels, stride, scale);
                    },
                );
            });
        })?;

        Ok(self.wake(ticking))
    }

    /// The stack grows downward from a bottom edge: cards mirror vertically.
    fn bottom(&self) -> bool {
        self.placement.is_some_and(|(_, anchor, ..)| {
            anchor.contains(Anchor::Bottom) && !anchor.contains(Anchor::Top)
        })
    }

    /// Place every card at its animated position for `now`.
    fn compose(&mut self, now: u64) {
        let poses = self.motion.poses(now);
        self.stack = self.base.placed(&poses, self.surface_height, self.bottom());
    }
}

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_outputs!(State);
stilra_wlclient::delegate_layer!(State);
stilra_wlclient::delegate_scaling!(State);
stilra_app::delegate_frost!(State);
