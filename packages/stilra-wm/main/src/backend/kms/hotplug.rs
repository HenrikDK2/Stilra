use super::{routed::Routed, seat::KeyboardPointer, seat::Seat, session::Session};
use crate::input::caps::SeatCapsState as _;
use crate::input::keys::KeyEntryState;
use crate::{state::State, trace::Event};
use std::{
    io,
    os::{fd::AsFd, unix::fs::MetadataExt},
    path::Path,
};
use wm_kms::plan;

use stilra_sys::{event::Poll, file_limit::exhausted, inotify::DirectoryWatch};
use stilra_sys_display::evdev;

pub(super) use wm_input::nodes::{Changes, Node, watch_nodes};

pub(super) const TOKEN: u64 = 1 << 55;
// Keep evdev slots below KMS control tokens and above fixed event-loop tokens.
pub(super) const INPUT_TOKEN_BASE: u64 = 1 << 54;
const DIRECTORY: &str = "/dev/input";

pub(super) fn watch(poll: &Poll) -> io::Result<DirectoryWatch> {
    watch_nodes(poll, Path::new(DIRECTORY), TOKEN)
}

impl Session<'_> {
    /// The connectors changed: a wake or a resume that waits tries again in this pass.
    pub(super) fn power_uevent(&mut self) -> io::Result<()> {
        let waits = self.heads().any(|head| head.power.retry_at.is_some()) || self.wait.active();

        if !self.connectors.changed(self.poll) {
            return Ok(());
        }

        self.monitors.changed();

        if waits {
            wm_profile_report::frames::gauges::request(
                wm_profile_report::frames::gauges::OUTPUT_HOTPLUG,
            );
            self.wait.look_now();

            for head in self.heads_mut() {
                if head.power.retry_at.take().is_some() {
                    head.cancel_repaint()?;
                }
            }

            if self.wait.active() {
                self.head.cancel_repaint()?;
            }
        }
        Ok(())
    }

    pub(super) fn input_nodes_changed(&mut self, state: &mut State) -> plan::Result<()> {
        let changes = Changes::drain(&self.seat.hotplug, Path::new(DIRECTORY))?;

        if self.head.phase == wm_kms_api::phase::Phase::Active {
            self.seat.apply_node_changes(&changes, state)?;
            self.look_again_when_short();
        }

        Ok(())
    }

    pub(crate) fn reconcile_inputs(&mut self, state: &mut State) -> plan::Result<()> {
        self.seat.reconcile(state)?;
        self.look_again_when_short();
        Ok(())
    }

    pub(crate) fn open_inputs(&mut self, state: &mut State) -> plan::Result<()> {
        self.reconcile_inputs(state)?;
        self.seat.check_inventory(state)
    }

    pub fn pause_input(&mut self, device: stilra_login::DeviceId, state: &mut State) {
        self.seat.pause_input(device, state);
    }

    fn look_again_when_short(&mut self) {
        if !std::mem::take(&mut self.seat.short) {
            return;
        }

        self.wait.put_off_inputs(stilra_sys::time::monotonic_ns());

        if let Err(error) = self.arm_retry() {
            stilra_log::warn!("input", "retry timer: {error}");
        }
    }
}

impl Seat<'_> {
    fn reconcile(&mut self, state: &mut State) -> plan::Result<()> {
        let everything = Changes {
            everything: true,
            ..Changes::default()
        };

        self.apply_node_changes(&everything, state)
    }

    /// Drops devices whose node went away and opens nodes that became available.
    /// Only a node that is not open yet costs a sysfs scan.
    fn apply_node_changes(&mut self, changes: &Changes, state: &mut State) -> plan::Result<()> {
        for slot in 0..self.inputs.len() {
            let replaced = self.inputs[slot].as_ref().is_some_and(|input| {
                // perf-ok: small bounded `gone`; linear scan beats building an index
                (changes.everything || changes.gone.contains(&input.path))
                    && input.node.replaced(&input.path)
            });

            if replaced {
                self.remove_input(slot, state);
            }
        }

        let open = |path: &Path| self.inputs.iter().flatten().any(|input| input.path == path);

        if !changes.everything && !changes.openable.iter().any(|path| !open(path)) {
            return Ok(());
        }

        state.trace.push(Event::Number("kms-input-scan", 0));
        let skip = |path: &Path| !changes.wants(path, open);

        let mut short = false;
        let found = plan::open_new_inputs(
            false,
            |path| {
                let opened = self.devices.borrow_mut().input(path);
                short |= opened.as_ref().is_err_and(exhausted);
                opened
            },
            skip,
        );

        match found {
            Ok(inputs) => {
                for input in inputs {
                    self.add_input(input, state);
                }
            }
            Err(error) => {
                stilra_log::warn!("input", "cannot list input devices yet: {error}");
                short = true;
            }
        }

        self.short |= short;
        Ok(())
    }

    /// Reports what was opened and fails without a keyboard; takes over the lock lights.
    fn check_inventory(&mut self, state: &mut State) -> plan::Result<()> {
        let inputs = || self.inputs.iter().flatten();
        let keyboards = inputs().filter(|input| input.is_keyboard).count();
        let routes = || inputs().filter_map(|input| input.routed.as_ref());
        let pointers = routes().filter(|route| route.pointer()).count();
        let touch = routes().filter(|route| route.touch()).count();
        stilra_log::info!(
            "input",
            pointer = pointers,
            keyboard = keyboards,
            touch = touch,
            "KMS input inventory"
        );
        stilra_log::debug!("input", opened = inputs().count(), "Probed evdev devices");

        if !inputs().any(|input| input.typing_keyboard) {
            return Err("no accessible evdev keyboard for emergency exit".into());
        }

        let num_lock = self
            .inputs
            .iter()
            .flatten()
            .filter(|input| input.typing_keyboard)
            .find_map(|input| input.device.num_lock_led().ok().flatten());

        if let Some(enabled) = num_lock {
            state.set_num_lock(enabled);
        }

        state.init_caps_lock(|| {
            self.inputs
                .iter()
                .flatten()
                .filter(|input| input.typing_keyboard)
                .find_map(|input| input.device.caps_lock_led().ok().flatten())
        });

        Ok(())
    }

    fn add_input(&mut self, input: plan::ReadableInput, state: &mut State) {
        let plan::ReadableInput {
            path,
            name,
            device,
            kind,
            capabilities,
        } = input;
        let Some(mut routed) = Routed::classify(kind, &name, &device, &capabilities) else {
            stilra_log::warn!(
                "input",
                "skipping {} ({name}): invalid {kind:?} axis ranges",
                path.display()
            );
            return;
        };

        if matches!(
            kind,
            evdev::Kind::Keyboard | evdev::Kind::Mouse | evdev::Kind::Touchpad
        ) && let Err(error) = device.grab(true)
        {
            stilra_log::warn!("input", "skipping {}: {error}", path.display());
            return;
        }

        let (Ok(keys), Ok(metadata)) = (device.key_state(), device.metadata()) else {
            stilra_log::warn!(
                "input",
                "skipping {}: device state unavailable",
                path.display()
            );
            let _ = device.grab(false);
            return;
        };

        let slot = self
            .inputs
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.inputs.len());
        let token = super::hotplug::INPUT_TOKEN_BASE + slot as u64;
        if let Err(error) = self.poll.watch(device.as_fd(), token) {
            stilra_log::warn!("input", "skipping {}: {error}", path.display());
            // The seat keeps the open file, and a grab on it would refuse the next attempt.
            let _ = device.grab(false);
            self.short = true;
            return;
        }
        // Static label per device kind: `name_wakeup` stores OnceLock<&'static str>,
        // so leaking a per-open String would leak on every hotplug reconnect.
        stilra_sys::event::name_wakeup(token, evdev_wakeup_name(kind, capabilities.mouse_events()));
        let keyboard = kind == evdev::Kind::Keyboard;
        let typing_keyboard = keyboard && capabilities.keyboard();
        stilra_log::info!(
            "input",
            slot = slot,
            device = path,
            name = name,
            kind = kind,
            keyboard = keyboard,
            pointer = routed.as_ref().is_some_and(Routed::pointer),
            touch = routed.as_ref().is_some_and(Routed::touch),
            "opened KMS input device"
        );
        let (keys, pre_held) = wm_input::key_state::KeyState::from_device(&keys, &mut self.held);

        if !pre_held.is_empty() {
            let time = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;
            for code in pre_held {
                if !state.seat.pressed[code] {
                    state.key(time, code as u32, true);
                }
            }
        }

        if let Some(device) = &mut routed {
            device.register(state);
        }

        state
            .trace
            .push(Event::Number("kms-input-add", slot as u64));
        let input = Some(KeyboardPointer {
            is_keyboard: keyboard,
            typing_keyboard,
            path,
            node: metadata.into(),
            device,
            keys,
            incomplete_frame: false,
            routed,
        });

        if slot == self.inputs.len() {
            self.inputs.push(input);
        } else {
            self.inputs[slot] = input;
        }
    }

    fn pause_input(&mut self, device: stilra_login::DeviceId, state: &mut State) {
        let slot = self.inputs.iter().position(|input| {
            input.as_ref().is_some_and(|input| {
                input
                    .device
                    .metadata()
                    .is_ok_and(|meta| stilra_login::DeviceId::from(meta.rdev()) == device)
            })
        });

        if let Some(slot) = slot {
            self.remove_input(slot, state);
        }
    }

    pub(super) fn remove_input(&mut self, slot: usize, state: &mut State) {
        self.release_pressed(slot, state);

        if let Some(input) = self.inputs[slot].take() {
            let _ = self.poll.unwatch(input.device.as_fd());
            let _ = input.device.grab(false);
        }

        state
            .trace
            .push(Event::Number("kms-input-remove", slot as u64));
    }
}

/// `mouse`: the node also sends motion, wheel or button events. A mouse with extra keys counts
/// as a keyboard, so the name says both.
fn evdev_wakeup_name(kind: evdev::Kind, mouse: bool) -> &'static str {
    match kind {
        evdev::Kind::Keyboard if mouse => "evdev: keyboard+mouse",
        evdev::Kind::Keyboard => "evdev: keyboard",
        evdev::Kind::Mouse => "evdev: mouse",
        evdev::Kind::Touchpad => "evdev: touchpad",
        evdev::Kind::Touchscreen => "evdev: touchscreen",
        evdev::Kind::Tablet => "evdev: tablet",
        evdev::Kind::TabletPad => "evdev: tablet-pad",
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
