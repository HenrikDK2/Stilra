use crate::{
    Result,
    bars::Bars,
    config::Config,
    motion::{ActionTint, Edge, Motion},
    service::Service,
    toast::{Card, Command, Stack},
};

use stilra_wlclient::{FrameClock, monotonic_ns};

#[path = "view_handlers.rs"]
mod handlers;
#[path = "view_layout.rs"]
mod layout_impl;
#[path = "view_paint.rs"]
mod paint;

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

/// Retry cadence while a paced frame waits on a buffer release, and the lost-callback
/// timeout of the remaining-time bar (hidden or occluded toasts get no callbacks).
pub const TICK_NS: u64 = 250_000_000;
/// The remaining-time bar steps at most this often (30 per second). Each step commit
/// costs the daemon two wakes: its timer and the compositor's buffer release.
const STEP_NS: u64 = 33_333_333;
/// A frame callback for a card transition that has not fired by now is presumed lost.
const FRAME_TIMEOUT_NS: u64 = 120_000_000;

use stilra_app::{Frost, FrostRegion, NamedView, PixelCanvas};
use stilra_ui::{
    Rect, Scale, Shapes, Text,
    interact::{Focus, Interact, PointerHit},
    widgets::Widgets,
};
use stilra_wlclient::panel_protocol::panel::wm_panel_v1::{self, WmPanelV1};

use stilra_wlclient::{
    Globals, LayerHandler, LayerSurface, OutputHandler, Outputs, ScaleHandler, Scaling, Seat, Size,
    cursor_shapes::{
        wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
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
    pub commands: std::collections::VecDeque<Command>,
    pub seat: Seat<u32>,
    /// Painted and hit-tested cards at their animated positions.
    pub stack: Stack,
    base: Stack,
    motion: Motion<Card>,
    tint: ActionTint,
    clock: FrameClock,
    animating: Pace,
    surface_height: i32,
    /// When the outstanding frame callback was requested.
    last_frame: u64,
    /// When a repaint was last asked for.
    last_tick: u64,
    /// When the remaining-time bar is next due a step; `None` when no step is pending.
    step_at: Option<u64>,
    pub pointer: Interact,
    pub focus: Focus,
    pub reply: crate::reply::Reply,
    /// Extra popups revealed by clicking "+N more", beyond `visible-count`.
    pub revealed: usize,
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
    pub(crate) text: Text,
    shapes: Shapes,
    canvas: PixelCanvas,
    bars: Bars,
    sprites: crate::sprites::Sprites,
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
            commands: std::collections::VecDeque::new(),
            seat: Seat::<u32>::builder()
                .pointer()
                .keyboard()
                .bind(globals, queue)
                .unwrap_or_default(),
            stack: Stack::default(),
            base: Stack::default(),
            motion: Motion::new(Edge::Right),
            clock: FrameClock::new(),
            tint: ActionTint::default(),
            animating: Pace::Idle,
            surface_height: 0,
            last_frame: 0,
            last_tick: 0,
            step_at: None,
            pointer: Interact::default(),
            focus: Focus::default(),
            reply: crate::reply::Reply::default(),
            revealed: 0,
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
            bars: Bars::default(),
            sprites: crate::sprites::Sprites::default(),
            placement: None,
            cursor_shapes: globals.try_bind(queue, 1),
            queue: queue.clone(),
        })
    }

    pub fn interacting(&self) -> bool {
        // Pointer over a card, a Tab-focused control, or typing a reply. Keyboard
        // focus alone (left behind by a click) must not pin the popups.
        self.pointer_inside || self.reply.id().is_some() || self.focus.current().is_some()
    }

    /// Lost-callback timeout: short for card transitions, a bar tick for the bar alone.
    fn frame_timeout(&self) -> u64 {
        match self.animating {
            Pace::Running => FRAME_TIMEOUT_NS,
            Pace::Idle => TICK_NS,
        }
    }

    /// Next monotonic wakeup this view needs. Card transitions are paced by frame
    /// callbacks, so the timer only covers a lost callback (from when it was requested)
    /// or a declined paint (no released buffer yet). The countdown bar alone has no
    /// callback loop: it wakes when its next step is due, none while held or settled.
    /// Release and configure events wake the loop by themselves.
    pub fn wake(&self, animating: bool, ticking: bool) -> Option<u64> {
        if animating {
            if self.clock.ready() {
                Some(self.last_tick + TICK_NS)
            } else {
                Some(self.last_frame + self.frame_timeout())
            }
        } else if ticking {
            self.step_at
        } else {
            None
        }
    }

    pub fn update_cursor(&mut self, hit: PointerHit<usize>) {
        // A body with a default command and the overflow row have no button
        // label, but both are actionable. Reply::hit already excludes inert pixels.
        self.seat.set_pointer_cursor(
            self.cursor_shapes.as_ref(),
            &self.queue,
            stilra_app::pointer::shape(hit),
        );
    }

    /// Pick up reduced-motion and speed changes after a config reload.
    pub fn refresh_motion(&mut self) {
        self.motion.refresh();
    }

    fn hide(&mut self) {
        self.view = None;
        self.role = None;
        self.placement = None;
        self.pointer = Interact::default();
        self.tint = ActionTint::default();
        self.focus = Focus::default();
        self.pointer_inside = false;
        self.reply.close();
        self.frost_region = FrostRegion::default();
        // Toasts are hidden most of the time: drop the paint buffer, card
        // layout and shape masks, then return the freed heap to the kernel.
        self.canvas = PixelCanvas::default();
        self.bars.clear();
        self.sprites.clear();
        self.stack = Stack::default();
        self.base = Stack::default();
        self.animating = Pace::Idle;
        self.surface_height = 0;
        self.last_frame = 0;
        self.last_tick = 0;
        self.step_at = None;
        self.clock.reset();
        self.shapes.clear_masks();
        self.shapes = Shapes::default();
        // PERF: reclaim cached notification text/glyphs while toasts are hidden.
        self.text.trim_idle();
        stilra_sys::memory::release_unused_heap();
    }

    pub fn update(&mut self, service: &Service, queue: &QueueHandle<Self>) -> Result<Option<u64>> {
        let history = service.server.history();
        let now = monotonic_ns();
        let ticking = service.config.progress_bar && history.counting();

        if should_hide(
            self.privacy,
            history.toasts().next().is_some(),
            self.motion.active(now),
        ) {
            if self.view.is_some() {
                self.hide();
            }
            if self.privacy || self.motion.active(now) {
                self.motion = Motion::new(self.motion.edge);
            }
            self.changed = false;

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
        let animating = self.animating == Pace::Running;

        if !self.clock.ready() && now.saturating_sub(self.last_frame) >= self.frame_timeout() {
            self.clock.reset();
        }

        let compose = relayout || (animating && self.clock.ready());

        if compose {
            self.compose(now);
            if self.pointer_inside {
                self.track_pointer(self.seat.position());
            }
        }

        let key = self.pointer.hovered().and_then(|index| {
            let target = self.stack.targets.get(index)?;
            target.label.as_ref().map(|_| (target.card, index))
        });
        let pressed = key.is_some_and(|(_, index)| self.pointer.pressed() == Some(index));
        let pending = self.tint.pending;
        let moving = self.tint.step(key, pressed, now, self.motion.unit);
        let animating = animating || moving;
        let frame = compose || (pending && (!moving || self.clock.ready()));
        if frame {
            self.repaint();
        }

        let instant = stilra_sys::time::instant();
        let fills = self.stack.timer_fills(history, instant);

        // The countdown alone steps on its own timer, never from a callback loop.
        if ticking && !animating && self.step_at.is_none_or(|due| now >= due) {
            if !frame {
                self.bar_frame(&fills);
            }

            self.step_at = self.stack.next_fill_change(history, instant).map(|wait| {
                (now + wait.as_nanos() as u64 + 1_000_000).max(self.last_tick + STEP_NS)
            });
        }

        let editing = self.focus.current().is_none() && self.seat.keyboard_focus().is_some();
        let (caret, changed) = self.reply.advance(editing, now);
        if changed {
            self.repaint();
        }

        let theme = &service.config.theme;
        self.draw(history, theme, (queue, now, animating), fills)?;

        Ok(self.wake(animating, ticking).into_iter().chain(caret).min())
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

/// Toasts must disappear immediately under privacy hold, even mid-animation;
/// otherwise wait for exit motion to finish after the last toast leaves.
fn should_hide(privacy: bool, has_toasts: bool, motion_active: bool) -> bool {
    privacy || (!has_toasts && !motion_active)
}

stilra_wlclient::delegate_core!(State);
stilra_wlclient::delegate_outputs!(State);
stilra_wlclient::delegate_layer!(State);
stilra_wlclient::delegate_scaling!(State);
stilra_app::delegate_frost!(State);

#[cfg(test)]
mod tests {
    use super::should_hide;

    #[test]
    fn privacy_hold_hides_immediately_even_while_animating() {
        assert!(should_hide(true, false, true));
        assert!(should_hide(true, true, true));
        assert!(should_hide(true, true, false));
        assert!(should_hide(true, false, false));
    }

    #[test]
    fn without_privacy_hold_normal_exit_motion_completes() {
        assert!(!should_hide(false, false, true));
        assert!(!should_hide(false, true, false));
        assert!(!should_hide(false, true, true));
        assert!(should_hide(false, false, false));
    }
}
