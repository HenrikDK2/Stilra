//! Work each main-loop pass does between dispatching events and drawing.

use crate::capture::indicator::IndicatorState as _;
use crate::capture::share::picker::PickerState as _;
use crate::capture::underlay::UnderlayState as _;
use crate::handlers::desktop::panel::PanelRequestState as _;
use crate::handlers::desktop::panel::hold::PanelHoldState as _;
use crate::handlers::desktop::workspace::WorkspaceState as _;
use crate::handlers::session::session_lock::recovery::SessionLockRecoveryState as _;
use crate::handlers::shell::foreign_toplevel::ForeignToplevelState as _;
#[cfg(feature = "testing")]
use crate::handlers::test_control::HandlersTestControlState as _;
use crate::input::pointer::coalesce::CoalesceState as _;
use crate::output::hotplug::HotplugState as _;
use crate::render::animation::advance::AnimationAdvanceState as _;
use crate::render::white_ease::WhiteEaseState as _;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::session::spawn::screenshot::SpawnScreenshotState as _;
use crate::state::State;
use crate::state::contracts::OutputGlobalsState as _;
use crate::state::contracts::SessionLockPresentedState as _;
use crate::state::contracts::SessionLockSurfaceState as _;
use crate::window_management::arrange::configure::ArrangeConfigureState as _;
use crate::window_management::lifecycle::LifecycleState as _;
use wayland_server::{Display, DisplayHandle};

/// Pass behaviour of the compositor.
pub(crate) trait PassState: Sized {
    /// Send batched protocol updates, then prepare captures for the coming draw.
    fn before_draw(&mut self, display: &DisplayHandle);
    /// Closes the layer surfaces of outputs that are gone, such as their panel and an open
    /// launcher. Their client can create them again elsewhere.
    fn close_layers_without_output(&mut self);
    /// Key, button and focus delivery advance the serial. Configures can also
    /// advance it, so this hint may also flush batched protocol updates.
    /// A clean pass only needs its usual end-of-turn flush.
    fn pending_input<'a>(
        &self,
        previous_serial: u32,
        display: &'a mut Display<Self>,
    ) -> Option<&'a mut Display<Self>>;
    /// Call only once the backend has decided to draw. A deferred frame can
    /// leave everything batched until the unconditional flush after draw.
    fn flush_before_compose(&mut self, input: Option<&mut Display<Self>>) -> std::io::Result<()>;
    /// Whether a pass that dispatched only no-work maintenance timers can skip
    /// `before_draw` and `display.flush_clients()`: no client events, damage,
    /// pending releases, scheduled commits, animations, capture or held motion.
    fn maintenance_quiet(&self, previous_serial: u32, previous_seq: u64) -> bool;
    /// Shared `before_draw` safety guards for fast-path passes (coalesced evdev and
    /// pure callback-only Wayland turns).
    fn before_draw_quiet(&self, previous_serial: u32, previous_seq: u64) -> bool;
    fn test_control_pending(&self) -> bool;
    /// Whether a pure coalesced-in-place evdev pass can skip `before_draw` without
    /// delaying animations, idle wakeups, protocol updates, or due motion delivery.
    fn evdev_quiet(&mut self, evdev_only: bool, previous_serial: u32, previous_seq: u64) -> bool;
    /// Whether a pure callback-only Wayland client turn can skip `x.update`,
    /// `before_draw`, and `display.flush_clients()`: all `maintenance_quiet`
    /// invariants plus all `before_draw` protocol/session guards must hold.
    fn callbacks_quiet(
        &self,
        callbacks_only: bool,
        previous_serial: u32,
        previous_seq: u64,
    ) -> bool;
    fn has_unsynced_outputs(&self) -> bool;
    /// Whether the end-of-turn `display.flush_clients()` can be skipped because
    /// the turn only updated coalesced pointer motion in place, ran pure no-work
    /// maintenance timers, or processed pure callback-only client commits,
    /// queuing no Wayland client events.
    fn needs_client_flush(
        &mut self,
        previous_serial: u32,
        previous_seq: u64,
        evdev_only: bool,
        quiet_pass: bool,
    ) -> bool;
    fn flush_client_events(&mut self, display: &mut Display<Self>) -> std::io::Result<()>;
    fn flush_wayland(display: &mut Display<Self>) -> std::io::Result<()>;
}

impl PassState for State {
    fn before_draw(&mut self, display: &DisplayHandle) {
        let _prepare = stilra_trace::profile::span!("prepare-draw");
        // Input and inhibitor changes of this pass end idle before the frame is drawn.
        self.idle_after_dispatch();

        // First: the frame shows animations at the time it is drawn.
        if self.any_animation_active() {
            let now = stilra_sys::time::monotonic_ns();
            self.advance_white_ease(now);
            self.animate(now);
        }

        let outputs_changed = self.sync_output_globals(display);
        let panel_dirty = self.panel.dirty;

        if outputs_changed || panel_dirty {
            self.pointer.motion.note_client_event();
            self.sync_workspace_groups(display);
        }

        if outputs_changed {
            let outputs = &self.outputs;
            self.displays.wl.retain(|object| {
                let id = crate::output::outputs::output_id(object);
                outputs.iter().any(|output| output.id == id)
            });
            // After the globals: a client told to close must not try the same output again.
            self.close_layers_without_output();
        }

        self.announce_focused_output();

        self.flush_due_motion();
        self.flush_configures();
        #[cfg(feature = "testing")]
        self.flush_test_control();

        if !self.session.lock.locked() && (self.shell.foreign.dirty || self.panel.icons_dirty) {
            self.pointer.motion.note_client_event();
        }

        self.flush_foreign(display);

        if self.session.lock.locked() {
            self.pointer.motion.note_client_event();
        }

        self.recover_lock(display);

        if self.session.programs.lock_watcher_running() {
            // `D` needs both a lock surface to unlock with and a presented lock.
            let recovering = self.session.lock.watcher_managed();
            let drawn = self.lock_presented() && self.lock_surface_id().is_some();
            self.session
                .programs
                .report_lock(recovering, recovering && drawn);
        }

        if self.session.programs.has_screenshot_request() {
            self.pointer.motion.note_client_event();
        }

        self.start_screenshot(display);

        if self.panel.dirty {
            self.pointer.motion.note_client_event();
        }

        self.flush_panel();

        if !self.consent.share.picker.objects.is_empty() {
            self.pointer.motion.note_client_event();
        }

        self.flush_share();

        // Last: exclusions follow the surface state the flushes above settled.
        self.prepare_capture();
        self.prepare_share_indicator();
    }

    fn close_layers_without_output(&mut self) {
        for index in 0..self.surfaces.len() {
            let layer = &self.surfaces[index].layer_shell;

            if self.output_by_id(layer.output).is_none()
                && let Some(role) = &layer.role
            {
                role.closed();
                self.unmap_surface(index);
            }
        }
    }

    fn pending_input<'a>(
        &self,
        previous_serial: u32,
        display: &'a mut Display<Self>,
    ) -> Option<&'a mut Display<Self>> {
        let queued = self.serial != previous_serial || self.pointer.frame_queued.get();
        (queued && !self.dirty.is_empty()).then_some(display)
    }

    fn flush_before_compose(&mut self, input: Option<&mut Display<Self>>) -> std::io::Result<()> {
        if let Some(display) = input {
            self.flush_client_events(display)?;
        }

        Ok(())
    }

    fn maintenance_quiet(&self, previous_serial: u32, previous_seq: u64) -> bool {
        self.serial == previous_serial
            && self.clock.seq == previous_seq
            && !self.pointer.frame_queued.get()
            && !self.pointer.motion.has_held()
            && self.dirty.is_empty()
            && !self.panel.dirty
            && !self.any_animation_active()
            && !self.sync.release.pending()
            && !self.sync.scheduler.queued
            && !self.capture.active()
    }

    fn before_draw_quiet(&self, previous_serial: u32, previous_seq: u64) -> bool {
        !(self.pointer.motion.client_events_queued
            || self.serial != previous_serial
            || self.clock.seq != previous_seq
            || self.pointer.frame_queued.get()
            || self.any_animation_active()
            || self.panel.dirty
            || self.panel.icons_dirty
            || self.shell.foreign.dirty
            || self.capture.active()
            || !self.capture.exclude.is_empty()
            || !self.capture.indicator.strips.is_empty()
            || self.session.lock.locked()
            || self.session.programs.lock_watcher_running()
            || self.session.programs.has_screenshot_request()
            || !self.consent.share.picker.objects.is_empty()
            || self.consent.share.picker.focused != self.focused
            || self.sync.scheduler.queued
            || self.is_idle_away()
            || self.has_unsynced_outputs()
            || self.focused_output_unannounced()
            || self.test_control_pending())
    }

    fn test_control_pending(&self) -> bool {
        #[cfg(feature = "testing")]
        {
            self.has_test_control_pending()
        }

        #[cfg(not(feature = "testing"))]
        {
            false
        }
    }

    fn evdev_quiet(&mut self, evdev_only: bool, previous_serial: u32, previous_seq: u64) -> bool {
        if !evdev_only
            || !self.pointer.motion.coalesced_in_place
            || !self.before_draw_quiet(previous_serial, previous_seq)
        {
            return false;
        }

        // Piggyback due motion delivery even when skipping `before_draw`; if it
        // fires, `frame_queued` becomes true so `needs_client_flush` still flushes.
        self.flush_due_motion();
        true
    }

    fn callbacks_quiet(
        &self,
        callbacks_only: bool,
        previous_serial: u32,
        previous_seq: u64,
    ) -> bool {
        callbacks_only
            && self.before_draw_quiet(previous_serial, previous_seq)
            && !self.pointer.motion.has_held()
            && self.dirty.is_empty()
            && !self.sync.release.pending()
    }

    fn has_unsynced_outputs(&self) -> bool {
        self.displays
            .unplugged
            .iter()
            .any(|output| output.global.is_some())
            || self.outputs.iter().any(|output| output.global.is_none())
    }

    fn needs_client_flush(
        &mut self,
        previous_serial: u32,
        previous_seq: u64,
        evdev_only: bool,
        quiet_pass: bool,
    ) -> bool {
        let coalesced = self.pointer.motion.take_coalesced_in_place();
        let other_client_events = self.pointer.motion.take_client_events_queued();
        let no_client_events = !other_client_events
            && self.serial == previous_serial
            && self.clock.seq == previous_seq
            && !self.pointer.frame_queued.get()
            && !self.panel.dirty;
        // PERF: skip `display.flush_clients()` on pure coalesced-in-place evdev
        // turns even while damage or animations are pending — every path that
        // queues Wayland client events advances `serial`/`clock.seq`, sets
        // `frame_queued`, or calls `note_client_event()`.
        let skip_evdev = evdev_only && coalesced && no_client_events && !self.capture.active();
        let skip_quiet = quiet_pass
            && no_client_events
            && self.dirty.is_empty()
            && !self.any_animation_active()
            && !self.pointer.motion.has_held()
            && !self.sync.release.pending()
            && !self.sync.scheduler.queued
            && !self.capture.active();
        !(skip_evdev || skip_quiet)
    }

    fn flush_client_events(&mut self, display: &mut Display<Self>) -> std::io::Result<()> {
        #[cfg(feature = "input-trace")]
        self.trace.before_client_flush();
        self.pointer.frame_queued.set(false);
        Self::flush_wayland(display)
    }

    #[inline]
    fn flush_wayland(display: &mut Display<Self>) -> std::io::Result<()> {
        let _flush = stilra_trace::profile::span!("wayland-flush");
        display.flush_clients()
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
