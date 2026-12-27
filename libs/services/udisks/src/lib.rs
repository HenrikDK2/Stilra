//! Filtered, asynchronous UDisks2 drive discovery and operations.

pub mod flash;
mod model;

use std::{
    collections::{BTreeMap, VecDeque},
    io,
    path::PathBuf,
};

use model::{BLOCK, DRIVE, ENCRYPTED, FILESYSTEM};
pub use model::{Disk, Volume};
use stilra_dbus::{
    Connection, Kind, Message, Value,
    object_manager::{MirrorBuilder, ObjectMirror},
};

const SERVICE: &str = "org.freedesktop.UDisks2";
const ROOT: &str = "/org/freedesktop/UDisks2";

/// A drive action. Unmount and eject process mounted filesystems in order.
/// ```
/// use stilra_udisks::Action;
/// let remove_safely = Action::Eject;
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Mount,
    Unmount,
    Eject,
}

/// The result of a command, including the failing filesystem's mount points.
/// ```
/// use stilra_udisks::Outcome;
/// let mounted_at = |outcome: Outcome| outcome.result.ok().flatten();
/// ```
pub struct Outcome {
    pub drive: String,
    pub result: Result<Option<PathBuf>, Failure>,
}

/// Details reported by UDisks2 for a failed command.
/// ```
/// use stilra_udisks::Failure;
/// let is_busy = |failure: &Failure| failure.busy;
/// ```
pub struct Failure {
    pub message: String,
    pub busy: bool,
    pub mounts: Vec<PathBuf>,
}

/// Service state and one in-flight drive operation. The caller owns bus readiness.
/// ```no_run
/// # fn example() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let mut client = stilra_udisks::Client::attach(&mut bus)?;
/// for mut message in bus.poll_read()? {
///     client.dispatch(&mut bus, &mut message)?;
/// }
/// let disks = client.disks();
/// # Ok(())
/// # }
/// ```
pub struct Client {
    mirror: ObjectMirror,
    disks: BTreeMap<String, Disk>,
    pending: Option<Pending>,
}

struct Step {
    path: String,
    interface: &'static str,
    method: &'static str,
    mounts: Vec<PathBuf>,
}

impl Step {
    fn send(&self, owner: &str, bus: &mut Connection) -> io::Result<u32> {
        bus.send(stilra_dbus::Proxy::new(&self.path, self.interface).call(
            owner,
            self.method,
            vec![Value::dict_sv([])],
        ))
    }
}

/// The calls of `action` in the order the drive needs them.
fn steps(disk: &Disk, action: Action) -> VecDeque<Step> {
    let mut steps = VecDeque::new();
    if action == Action::Eject && !disk.can_eject() {
        return steps;
    }

    if action == Action::Mount {
        if let Some(volume) = disk
            .volumes
            .iter()
            .filter(|volume| volume.mounts.is_empty())
            .max_by_key(|volume| volume.size)
        {
            steps.push_back(Step {
                path: volume.path.clone(),
                interface: FILESYSTEM,
                method: "Mount",
                mounts: Vec::new(),
            });
        }
    } else {
        steps.extend(
            disk.volumes
                .iter()
                .filter(|volume| !volume.mounts.is_empty())
                .map(|volume| Step {
                    path: volume.path.clone(),
                    interface: FILESYSTEM,
                    method: "Unmount",
                    mounts: volume.mounts.clone(),
                }),
        );

        if action == Action::Eject {
            steps.extend(disk.unlocked.iter().map(|path| Step {
                path: path.clone(),
                interface: ENCRYPTED,
                method: "Lock",
                mounts: Vec::new(),
            }));
            steps.push_back(Step {
                path: disk.path.clone(),
                interface: DRIVE,
                method: "PowerOff",
                mounts: Vec::new(),
            });
        }
    }

    steps
}

struct Pending {
    drive: String,
    serial: u32,
    step: Step,
    next: VecDeque<Step>,
}

impl Client {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            mirror: MirrorBuilder::new(SERVICE)
                .root(ROOT)
                .filter_properties(&[DRIVE, BLOCK, FILESYSTEM])
                .start(bus)?,
            disks: BTreeMap::new(),
            pending: None,
        })
    }

    pub fn disks(&self) -> &BTreeMap<String, Disk> {
        &self.disks
    }

    pub fn start(&mut self, bus: &mut Connection, drive: &str, action: Action) -> io::Result<bool> {
        let (Some(owner), Some(disk)) = (self.mirror.owner(), self.disks.get(drive)) else {
            return Ok(false);
        };

        if self.pending.is_some() {
            return Ok(false);
        }

        let mut steps = steps(disk, action);

        let Some(step) = steps.pop_front() else {
            return Ok(false);
        };

        let serial = step.send(owner, bus)?;
        self.pending = Some(Pending {
            drive: drive.into(),
            serial,
            step,
            next: steps,
        });

        Ok(true)
    }

    /// Returns whether disk data changed and any completed operation.
    pub fn dispatch(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<(bool, Option<Outcome>)> {
        let generation = self.mirror.generation();
        let mut changed = false;

        if self.mirror.dispatch(bus, message, |_, _| {})? {
            let disks = model::disks(self.mirror.objects());
            changed = disks != self.disks;
            self.disks = disks;
        }

        if generation != self.mirror.generation() {
            let outcome = self.pending.take().map(|pending| Outcome {
                drive: pending.drive,
                result: Err(Failure {
                    message: "Disk service disconnected".into(),
                    busy: false,
                    mounts: Vec::new(),
                }),
            });
            return Ok((changed, outcome));
        }

        let Some(owner) = self.mirror.owner() else {
            return Ok((changed, None));
        };

        if !matches!(message.kind, Kind::Return | Kind::Error)
            || !self
                .pending
                .as_ref()
                .is_some_and(|pending| Some(pending.serial) == message.reply_serial)
            || !message.is_reply_from(Some(owner))
        {
            return Ok((changed, None));
        }

        let mut pending = self.pending.take().expect("checked above");

        let result = if message.kind == Kind::Error {
            let busy =
                message.error_name.as_deref() == Some("org.freedesktop.UDisks2.Error.DeviceBusy");
            let text = match message.body.first() {
                Some(Value::String(text)) => text.clone(),
                _ => "Disk operation failed".into(),
            };

            Err(Failure {
                message: text,
                busy,
                mounts: pending.step.mounts,
            })
        } else if let Some(next) = pending.next.pop_front() {
            if next.method == "PowerOff"
                && !model::can_power_off(self.mirror.objects(), &pending.drive)
            {
                Err(Failure {
                    message: "This drive shares power with another drive or is no longer available"
                        .into(),
                    busy: false,
                    mounts: Vec::new(),
                })
            } else {
                pending.serial = next.send(owner, bus)?;
                pending.step = next;
                self.pending = Some(pending);
                return Ok((changed, None));
            }
        } else if pending.step.method == "Mount" {
            match message.body.first() {
                Some(Value::String(path)) if std::path::Path::new(path).is_absolute() => {
                    Ok(Some(PathBuf::from(path)))
                }
                _ => Err(Failure {
                    message: "Disk service returned no mount path".into(),
                    busy: false,
                    mounts: Vec::new(),
                }),
            }
        } else {
            Ok(None)
        };

        Ok((
            changed,
            Some(Outcome {
                drive: pending.drive,
                result,
            }),
        ))
    }
}

impl stilra_dbus::Service for Client {
    type Event = (bool, Option<Outcome>);

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        Self::attach(bus)
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Self::Event> {
        self.dispatch(bus, message)
    }
}
