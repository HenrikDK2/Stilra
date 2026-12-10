use super::{KeyboardPointer, Routed, Session, plan};
use crate::{state::State, trace::Event};
use std::{
    fs::{self, Metadata},
    io,
    os::{
        fd::AsFd,
        unix::{ffi::OsStrExt, fs::MetadataExt},
    },
    path::{Path, PathBuf},
};

use stilra_sys::{event::Poll, inotify::DirectoryWatch};
use stilra_sys_display::evdev;

pub(super) const TOKEN: u64 = 1 << 55;
const DIRECTORY: &str = "/dev/input";

pub(super) fn watch(poll: &Poll) -> io::Result<DirectoryWatch> {
    watch_nodes(poll, Path::new(DIRECTORY), TOKEN)
}

/// Clients opening and closing existing nodes (Steam polls controllers) wake nothing:
/// the watch reports nodes appearing, going away or changing access only.
pub(super) fn watch_nodes(poll: &Poll, directory: &Path, token: u64) -> io::Result<DirectoryWatch> {
    let watch = DirectoryWatch::nodes(&[directory.to_path_buf()])?;
    poll.watch(watch.as_fd(), token)?;

    Ok(watch)
}

/// Evdev node paths named by one drained batch of directory events.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Changes {
    /// Events were lost or the directory itself changed: check everything.
    pub everything: bool,
    /// Nodes that went away or were replaced; an open device there may be stale.
    pub gone: Vec<PathBuf>,
    /// Nodes that appeared or changed access and may now be openable.
    pub openable: Vec<PathBuf>,
}

impl Changes {
    pub fn drain(watch: &DirectoryWatch, directory: &Path) -> io::Result<Self> {
        let mut changes = Self::default();

        watch.drain(|event| {
            if event.overflow() || event.directory_changed() {
                changes.everything = true;
            }

            let Some(name) = event
                .name
                .filter(|name| name.as_bytes().starts_with(b"event"))
            else {
                return;
            };
            let path = directory.join(name);

            // A node moved or created over an existing name replaces it.
            if event.removed() || event.appeared() {
                changes.gone.push(path.clone());
            }

            if event.appeared() || event.attributes() {
                changes.openable.push(path);
            }
        })?;

        Ok(changes)
    }

    /// Whether `path` needs an open attempt, given which paths hold an open device.
    pub fn wants(&self, path: &Path, open: impl Fn(&Path) -> bool) -> bool {
        (self.everything || self.openable.iter().any(|candidate| candidate == path)) && !open(path)
    }
}

/// File identity detects replacement even when udev reuses the event number.
#[derive(PartialEq, Eq)]
pub(super) struct Node {
    filesystem: u64,
    inode: u64,
}

impl From<Metadata> for Node {
    fn from(metadata: Metadata) -> Self {
        Self {
            filesystem: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

impl Node {
    pub fn replaced(&self, path: &Path) -> bool {
        fs::metadata(path).map(Self::from).ok().as_ref() != Some(self)
    }
}

impl Session<'_> {
    pub(super) fn input_nodes_changed(&mut self, state: &mut State) -> plan::Result<()> {
        let changes = Changes::drain(&self.hotplug, Path::new(DIRECTORY))?;

        if self.phase == super::Phase::Active {
            self.apply_node_changes(&changes, state)?;
        }

        Ok(())
    }

    pub(crate) fn reconcile_inputs(&mut self, state: &mut State) -> plan::Result<()> {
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

        for input in
            plan::open_new_inputs(false, |path| self.devices.borrow_mut().input(path), skip)?
        {
            self.add_input(input, state)?;
        }

        Ok(())
    }

    pub(crate) fn open_inputs(&mut self, state: &mut State) -> plan::Result<()> {
        self.reconcile_inputs(state)?;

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

    fn add_input(&mut self, input: plan::ReadableInput, state: &mut State) -> plan::Result<()> {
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
            return Ok(());
        };

        if matches!(
            kind,
            evdev::Kind::Keyboard | evdev::Kind::Mouse | evdev::Kind::Touchpad
        ) && let Err(error) = device.grab(true)
        {
            stilra_log::warn!("input", "skipping {}: {error}", path.display());
            return Ok(());
        }

        let (Ok(keys), Ok(metadata)) = (device.key_state(), device.metadata()) else {
            stilra_log::warn!(
                "input",
                "skipping {}: device state unavailable",
                path.display()
            );
            return Ok(());
        };

        let slot = self
            .inputs
            .iter()
            .position(Option::is_none)
            .unwrap_or(self.inputs.len());
        let token = super::INPUT_TOKEN_BASE + slot as u64;
        self.poll.watch(device.as_fd(), token)?;
        // One small label per opened device, so wakeup reports name the hardware.
        stilra_sys::event::name_wakeup(token, Box::leak(format!("evdev: {name}").into_boxed_str()));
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
        let mut pressed = [false; 280];

        for code in [29, 97, 56, 100, 42, 54, 125, 126] {
            pressed[code] = keys[code / 8] & (1 << (code % 8)) != 0;
            self.held[code] += u32::from(pressed[code]);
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
            pressed,
            dropped: false,
            routed,
        });

        if slot == self.inputs.len() {
            self.inputs.push(input);
        } else {
            self.inputs[slot] = input;
        }

        Ok(())
    }

    pub fn pause_input(&mut self, device: stilra_login::DeviceId, state: &mut State) {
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

#[cfg(test)]
mod tests;
