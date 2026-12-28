//! Work each main-loop pass does between dispatching events and drawing.

use super::State;
use wayland_server::{Display, DisplayHandle};

impl State {
    /// Send batched protocol updates, then prepare captures for the coming draw.
    pub(crate) fn before_draw(&mut self, display: &DisplayHandle) {
        let _prepare = stilra_trace::profile::span!("prepare-draw");
        // Input and inhibitor changes of this pass end idle before the frame is drawn.
        self.idle_after_dispatch();

        // First: the frame shows animations at the time it is drawn.
        if self.any_animation_active() {
            self.animate(stilra_sys::time::monotonic_ns());
        }

        let outputs_changed = self.sync_output_globals(display);

        if outputs_changed || self.panel.dirty {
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
        self.flush_foreign(display);
        self.recover_lock(display);
        if self.session.programs.lock_watcher_running() {
            // `D` needs both a lock surface to unlock with and a presented lock.
            let recovering = self.session.lock.watcher_managed();
            let drawn = self.lock_presented() && self.lock_surface_id().is_some();
            self.session
                .programs
                .report_lock(recovering, recovering && drawn);
        }
        self.start_screenshot(display);
        self.flush_panel();
        self.flush_share();

        // Last: exclusions follow the surface state the flushes above settled.
        self.prepare_capture();
        self.prepare_share_indicator();
    }

    /// Closes the layer surfaces of outputs that are gone, such as their panel and an open
    /// launcher. Their client can create them again elsewhere.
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

    /// Key, button and focus delivery advance the serial. Configures can also
    /// advance it, so this hint may also flush batched protocol updates.
    /// A clean pass only needs its usual end-of-turn flush.
    pub(crate) fn pending_input<'a>(
        &self,
        previous_serial: u32,
        display: &'a mut Display<Self>,
    ) -> Option<&'a mut Display<Self>> {
        let queued = self.serial != previous_serial || self.pointer.frame_queued.get();
        (queued && !self.dirty.is_empty()).then_some(display)
    }

    /// Call only once the backend has decided to draw. A deferred frame can
    /// leave everything batched until the unconditional flush after draw.
    pub(crate) fn flush_before_compose(
        &mut self,
        input: Option<&mut Display<Self>>,
    ) -> std::io::Result<()> {
        if let Some(display) = input {
            self.flush_client_events(display)?;
        }
        Ok(())
    }

    /// Whether a pass that dispatched only no-work maintenance timers can skip
    /// `before_draw` and `display.flush_clients()`: no client events, damage,
    /// pending releases, scheduled commits, animations, capture or held motion.
    pub(crate) fn maintenance_quiet(&self, previous_serial: u32, previous_seq: u64) -> bool {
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

    /// Whether the end-of-turn `display.flush_clients()` can be skipped because
    /// the turn only updated coalesced pointer motion in place or ran pure
    /// no-work maintenance timers, queuing no Wayland client events.
    pub(crate) fn needs_client_flush(
        &mut self,
        previous_serial: u32,
        previous_seq: u64,
        evdev_only: bool,
        maintenance_only: bool,
    ) -> bool {
        let coalesced = self.pointer.motion.take_coalesced_in_place();
        let other_client_events = self.pointer.motion.take_client_events_queued();
        let quiet = !other_client_events
            && self.serial == previous_serial
            && self.clock.seq == previous_seq
            && !self.pointer.frame_queued.get()
            && self.dirty.is_empty()
            && !self.panel.dirty
            && !self.any_animation_active();
        // PERF: skip `display.flush_clients()` on pure coalesced-in-place evdev
        // turns or quiet maintenance-only timer wakes where no client events
        // (touch, tablet, scroll, key, button, idle resume, buffer release) were queued.
        let skip_evdev = evdev_only && coalesced && quiet && !self.capture.active();
        let skip_maintenance = maintenance_only
            && quiet
            && !self.pointer.motion.has_held()
            && !self.sync.release.pending()
            && !self.sync.scheduler.queued
            && !self.capture.active();
        !(skip_evdev || skip_maintenance)
    }

    pub(crate) fn flush_client_events(
        &mut self,
        display: &mut Display<Self>,
    ) -> std::io::Result<()> {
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
mod tests {
    use wm_core::layout::Rect;

    #[stilra_unit::test]
    fn needs_client_flush_skips_only_pure_coalesced_evdev_turns() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.dirty.clear();
        state.panel.dirty = false;
        let serial = state.serial;
        let seq = state.clock.seq;

        // Non-coalesced turn always flushes.
        assert!(state.needs_client_flush(serial, seq, true, false));

        // Pure coalesced-in-place evdev turn skips flush.
        state.pointer.motion.set_coalesced_in_place_for_test();
        assert!(!state.needs_client_flush(serial, seq, true, false));

        // Coalesced motion batched with touch/tablet/idle-resume MUST flush.
        state.pointer.motion.set_coalesced_in_place_for_test();
        state.pointer.motion.note_client_event();
        assert!(state.needs_client_flush(serial, seq, true, false));

        // If serial advanced (click/key/focus) or non-evdev token ran, must flush.
        state.pointer.motion.set_coalesced_in_place_for_test();
        assert!(state.needs_client_flush(serial.wrapping_sub(1), seq, true, false));
        state.pointer.motion.set_coalesced_in_place_for_test();
        assert!(state.needs_client_flush(serial, seq, false, false));

        // Active capture must flush queued capture events even on coalesced evdev turns.
        let id = state.capture.allocate_id();
        state.capture.sessions.push(crate::capture::Session::new(
            id,
            None,
            crate::capture::Content::Output { cursor: false },
        ));
        state.pointer.motion.set_coalesced_in_place_for_test();
        assert!(state.needs_client_flush(serial, seq, true, false));
    }

    #[stilra_unit::test]
    fn needs_client_flush_skips_quiet_maintenance_turns_only() {
        let (_display, mut state, _client) = crate::backend::kms::cursor_state();
        state.dirty.clear();
        state.panel.dirty = false;
        let serial = state.serial;
        let seq = state.clock.seq;

        // Pure quiet maintenance-only wake skips both before_draw and flush.
        assert!(state.maintenance_quiet(serial, seq));
        assert!(!state.needs_client_flush(serial, seq, false, true));

        // Non-maintenance wake always flushes.
        assert!(state.needs_client_flush(serial, seq, false, false));

        // Queued client event, damage, panel update, serial/seq advance, or scheduled commit MUST flush.
        state.pointer.motion.note_client_event();
        assert!(state.needs_client_flush(serial, seq, false, true));

        state.dirty.add(Rect::new(0, 0, 8, 8));
        assert!(!state.maintenance_quiet(serial, seq));
        assert!(state.needs_client_flush(serial, seq, false, true));
        state.dirty.clear();

        state.panel.dirty = true;
        assert!(!state.maintenance_quiet(serial, seq));
        assert!(state.needs_client_flush(serial, seq, false, true));
        state.panel.dirty = false;

        state.sync.scheduler.queued = true;
        assert!(!state.maintenance_quiet(serial, seq));
        assert!(state.needs_client_flush(serial, seq, false, true));
        state.sync.scheduler.queued = false;

        assert!(!state.maintenance_quiet(serial.wrapping_sub(1), seq));
        assert!(state.needs_client_flush(serial.wrapping_sub(1), seq, false, true));
        assert!(!state.maintenance_quiet(serial, seq.wrapping_sub(1)));
        assert!(state.needs_client_flush(serial, seq.wrapping_sub(1), false, true));
    }
}
