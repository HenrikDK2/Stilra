use std::{
    io,
    os::fd::AsFd,
    path::{Path, PathBuf},
};

use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Kind, Message, Type, Value, own_name, testing::FixtureObjects,
};

use stilra_sys::event::Poll;

const ROOT: &str = "/org/freedesktop/UDisks2";
const DISK: &str = "/org/freedesktop/UDisks2/drives/fixture";
const FIRST: &str = "/org/freedesktop/UDisks2/block_devices/first";
const SECOND: &str = "/org/freedesktop/UDisks2/block_devices/second";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";

fn mounts(path: Option<&Path>) -> Value {
    let bytes = Type::Basic('y');
    let paths = path
        .into_iter()
        .map(|path| {
            let encoded = path
                .as_os_str()
                .as_encoded_bytes()
                .iter()
                .copied()
                .chain([0]);
            Value::Array(bytes.clone(), encoded.map(Value::Byte).collect())
        })
        .collect();

    Value::Array(Type::Array(Box::new(bytes)), paths)
}

struct Fixture {
    objects: FixtureObjects,
    point: PathBuf,
    sibling: PathBuf,
    reject_once: bool,
    mounted: [bool; 2],
}

impl Fixture {
    fn new(point: PathBuf) -> Self {
        let mut objects = FixtureObjects::new(ROOT);
        objects.insert(
            DISK,
            DRIVE,
            [
                ("Model", Value::String("Two partitions".into())),
                ("Size", Value::U64(3_000_000_000)),
                ("Removable", Value::Bool(true)),
                ("CanPowerOff", Value::Bool(true)),
            ],
        );
        objects.insert(
            DISK,
            "org.freedesktop.UDisks2.Drive.Ata",
            [("SmartEnabled", Value::Bool(false))],
        );

        for (index, path) in [FIRST, SECOND].into_iter().enumerate() {
            objects.insert(
                path,
                BLOCK,
                [
                    ("Drive", Value::Path(DISK.into())),
                    ("DeviceNumber", Value::U64(0xf000 + index as u64)),
                    ("Size", Value::U64((index as u64 + 1) * 1_000_000_000)),
                ],
            );
            objects.insert(path, FS, [("MountPoints", mounts(None))]);
        }

        let sibling = point.with_file_name("other");

        Self {
            objects,
            point,
            sibling,
            reject_once: true,
            mounted: [false; 2],
        }
    }

    fn handle(&mut self, bus: &mut Connection, call: &Message) -> io::Result<()> {
        if let Some(reply) = self.objects.reply(call) {
            return bus.send(reply).map(|_| ());
        }

        let reply = match (call.member.as_deref(), call.path.as_deref()) {
            (Some("Mount"), Some(SECOND)) => {
                bus.send(self.objects.set(
                    DISK,
                    "org.freedesktop.UDisks2.Drive.Ata",
                    "SmartEnabled",
                    Value::Bool(true),
                )?)?;
                self.mounted = [true; 2];
                bus.send(self.objects.set(
                    FIRST,
                    FS,
                    "MountPoints",
                    mounts(Some(&self.sibling)),
                )?)?;
                bus.send(self.objects.set(
                    SECOND,
                    FS,
                    "MountPoints",
                    mounts(Some(&self.point)),
                )?)?;
                println!("mounted");
                call.reply(vec![Value::String(
                    self.point.to_string_lossy().into_owned(),
                )])
            }
            (Some("Unmount"), Some(FIRST | SECOND)) => {
                let path = call.path.as_deref().unwrap();
                let index = usize::from(path == SECOND);
                assert!(self.mounted[index]);

                if std::mem::take(&mut self.reject_once) {
                    println!("busy");
                    call.error("org.freedesktop.UDisks2.Error.DeviceBusy", "Device is busy")
                } else {
                    self.mounted[index] = false;
                    bus.send(self.objects.set(path, FS, "MountPoints", mounts(None))?)?;
                    println!("unmounted {index}");
                    call.reply(vec![])
                }
            }
            (Some("PowerOff"), Some(DISK)) => {
                assert_eq!(self.mounted, [false; 2]);
                bus.send(self.objects.remove(DISK, DRIVE).unwrap())?;
                println!("powered off");
                call.reply(vec![])
            }
            _ => panic!("Unexpected UDisks2 call: {:?}", call.member),
        };

        bus.send(reply)?;

        Ok(())
    }
}

fn main() -> io::Result<()> {
    let point = PathBuf::from(std::env::args_os().nth(1).expect("mount path"));
    let mut fixture = Fixture::new(point);
    let mut bus = Connection::session()?;
    let mut ownership = own_name(&mut bus, "org.freedesktop.UDisks2", DO_NOT_QUEUE)?;
    let poll = Poll::new()?;
    poll.watch(bus.as_fd(), 0)?;

    loop {
        poll.interest(bus.as_fd(), 0, true, bus.wants_write())?;
        poll.wait()?;
        bus.flush()?;

        for message in bus.poll_read()? {
            if ownership.handle(&message).is_some() && ownership.owned() {
                println!("ready");
            }

            if message.kind == Kind::Call {
                fixture.handle(&mut bus, &message)?;
            }
        }
    }
}
