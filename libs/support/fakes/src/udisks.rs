//! `org.freedesktop.UDisks2` with one removable USB drive (Python `files_udisks_peer.py`).
//!
//! Serves `GetManagedObjects`, `Block.OpenDevice` (the reply holds until the test releases it),
//! `Drive.PowerOff` and `Filesystem.Mount`/`Unmount`, which flip `MountPoints` and emit
//! `PropertiesChanged` before they reply.

use crate::bus::Peer;
use crate::runner::{Call, Handle, Log, Service, start};
use crate::value::{byte_string, path, string};
use std::fs::OpenOptions;
use std::io::Result;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use stilra_dbus::testing::FixtureObjects;
use stilra_dbus::{Message, Type, Value};

pub const NAME: &str = "org.freedesktop.UDisks2";
pub const DRIVE: &str = "/org/freedesktop/UDisks2/drives/Journey";
pub const BLOCK: &str = "/org/freedesktop/UDisks2/block_devices/journey";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";

struct Fake {
    objects: FixtureObjects,
    device: String,
    mount: String,
    hold_open: bool,
    held: Vec<Message>,
    mounted: bool,
    calls: Arc<Log<Call>>,
}

/// Handle on a running fake UDisks.
pub struct Udisks {
    handle: Handle<Fake>,
    calls: Arc<Log<Call>>,
}

fn mount_points(points: &[&str]) -> Value {
    let element = Type::parse("ay").expect("valid signature").remove(0);
    Value::Array(
        element,
        points.iter().map(|point| byte_string(point)).collect(),
    )
}

fn objects(device: &str) -> FixtureObjects {
    let capacity = Value::U64(1 << 30);
    let mut objects = FixtureObjects::new("/org/freedesktop/UDisks2");
    objects.insert(
        DRIVE,
        "org.freedesktop.UDisks2.Drive",
        [
            ("Model", string("Journey USB")),
            ("Removable", Value::Bool(true)),
            ("Size", capacity.clone()),
            ("CanPowerOff", Value::Bool(true)),
            ("MediaAvailable", Value::Bool(true)),
            ("Optical", Value::Bool(false)),
        ],
    );
    objects.insert(
        BLOCK,
        "org.freedesktop.UDisks2.Block",
        [
            ("Drive", path(DRIVE)),
            ("DeviceNumber", Value::U64(0)),
            ("Device", byte_string(device)),
            ("Id", string("files-journey-device")),
            ("IdLabel", string("Journey USB")),
            ("ReadOnly", Value::Bool(false)),
            ("Size", capacity),
            ("HintIgnore", Value::Bool(false)),
            ("HintSystem", Value::Bool(false)),
        ],
    );
    objects.insert(BLOCK, FILESYSTEM, [("MountPoints", mount_points(&[]))]);

    objects
}

impl Fake {
    fn set_mounted(&mut self, peer: &mut Peer, mounted: bool) {
        self.mounted = mounted;

        let points = if mounted {
            vec![self.mount.as_str()]
        } else {
            vec![]
        };
        let changed = self
            .objects
            .set(BLOCK, FILESYSTEM, "MountPoints", mount_points(&points))
            .expect("filesystem installed");
        let _ = peer.send(changed);
    }

    fn release(&self, peer: &mut Peer, call: &Message) {
        let reply = match OpenOptions::new().read(true).write(true).open(&self.device) {
            Ok(disk) => {
                let mut reply = call.reply(vec![Value::Fd(0)]);
                reply.fds.push(Arc::new(OwnedFd::from(disk)));
                reply
            }
            Err(error) => call.error("org.freedesktop.UDisks2.Error.Failed", &error.to_string()),
        };

        let _ = peer.send(reply);
    }
}

impl Service for Fake {
    fn names(&self) -> Vec<String> {
        vec![NAME.into()]
    }

    fn handle(&mut self, peer: &mut Peer, call: &Message) {
        self.calls.push(Call::of(call));

        match call.member.as_deref() {
            Some("OpenDevice") if self.hold_open => self.held.push(call.clone()),
            Some("OpenDevice") => self.release(peer, call),
            Some("PowerOff") => {
                let _ = peer.send(call.reply(vec![]));
            }
            Some("Mount" | "Unmount") => {
                let mounting = call.member.as_deref() == Some("Mount");
                self.set_mounted(peer, mounting);

                let body = if mounting {
                    vec![string(&self.mount)]
                } else {
                    vec![]
                };
                let _ = peer.send(call.reply(body));
            }
            _ => {
                let reply = self.objects.reply(call).unwrap_or_else(|| {
                    call.error("org.freedesktop.DBus.Error.UnknownMethod", "unknown method")
                });
                let _ = peer.send(reply);
            }
        }
    }
}

impl Udisks {
    /// Own the UDisks name on the bus at `address`; `device` is the file `OpenDevice` hands out
    /// and `mount` the path reported once mounted. `hold_open` parks `OpenDevice` replies until
    /// [`Udisks::release_open`].
    pub fn start(address: &str, device: &str, mount: &str, hold_open: bool) -> Result<Self> {
        let calls = Arc::new(Log::default());
        let fake = Fake {
            objects: objects(device),
            device: device.into(),
            mount: mount.into(),
            hold_open,
            held: Vec::new(),
            mounted: false,
            calls: calls.clone(),
        };

        Ok(Self {
            handle: start(address, fake)?,
            calls,
        })
    }

    /// Block until the peer calls `member`, then return the call.
    pub fn expect_call(&self, member: &str) -> Call {
        self.calls.expect(|call| call.member == member)
    }

    /// Like [`Udisks::expect_call`] with no time limit.
    pub fn take_call(&self, member: &str) -> Call {
        self.calls.take(|call| call.member == member)
    }

    /// Answer every parked `OpenDevice` with a descriptor of the device file.
    pub fn release_open(&self) {
        self.handle.run(|fake, peer| {
            for call in std::mem::take(&mut fake.held) {
                fake.release(peer, &call);
            }
        });
    }

    /// Change one property and emit `PropertiesChanged` for it.
    pub fn set_property(&self, object: &str, interface: &str, key: &str, value: Value) {
        let (object, interface, key) = (object.to_owned(), interface.to_owned(), key.to_owned());

        self.handle.run(move |fake, peer| {
            let signal = fake.objects.set(&object, &interface, &key, value);
            let _ = peer.send(signal.expect("interface installed"));
        });
    }

    /// Drop the drive's block interface as an unplug does, emitting `InterfacesRemoved`.
    pub fn unplug(&self) {
        self.handle.run(|fake, peer| {
            for interface in ["org.freedesktop.UDisks2.Block", FILESYSTEM] {
                if let Some(signal) = fake.objects.remove(BLOCK, interface) {
                    let _ = peer.send(signal);
                }
            }
        });
    }

    /// Whether the filesystem currently reports a mount point.
    pub fn mounted(&self) -> bool {
        self.handle.run(|fake, _| fake.mounted)
    }
}
