use std::{
    fs::OpenOptions,
    io::{self, BufRead},
    os::fd::AsFd,
    path::{Path, PathBuf},
    sync::Arc,
};

use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Kind, Message, Type, Value, own_name, testing::FixtureObjects,
};

use stilra_sys::{event::Poll, fs::OPEN_EXCLUSIVE};

const ROOT: &str = "/org/freedesktop/UDisks2";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FS: &str = "org.freedesktop.UDisks2.Filesystem";
const TARGET: &str = "/org/freedesktop/UDisks2/drives/target";
const DEVICE: &str = "/org/freedesktop/UDisks2/block_devices/target";
const SYSTEM: &str = "/org/freedesktop/UDisks2/drives/system";
const SYSTEM_BLOCK: &str = "/org/freedesktop/UDisks2/block_devices/system";
const SMALL: &str = "/org/freedesktop/UDisks2/drives/small";
const SMALL_BLOCK: &str = "/org/freedesktop/UDisks2/block_devices/small";

fn bytes(path: &Path) -> Value {
    let bytes = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .copied()
        .chain([0]);
    Value::Array(Type::Basic('y'), bytes.map(Value::Byte).collect())
}

fn mounts(path: Option<&Path>) -> Value {
    Value::Array(
        Type::Array(Box::new(Type::Basic('y'))),
        path.into_iter().map(bytes).collect(),
    )
}

fn drive(model: &str) -> [(&str, Value); 6] {
    [
        ("Model", Value::String(model.into())),
        ("MediaAvailable", Value::Bool(true)),
        ("Optical", Value::Bool(false)),
        ("ConnectionBus", Value::String("usb".into())),
        ("CanPowerOff", Value::Bool(true)),
        ("SiblingId", Value::String(String::new())),
    ]
}

fn block<'a>(drive: &str, path: &Path, size: u64) -> [(&'a str, Value); 8] {
    [
        ("Drive", Value::Path(drive.into())),
        ("Device", bytes(path)),
        ("DeviceNumber", Value::U64(0)),
        ("Size", Value::U64(size)),
        ("Id", Value::String(drive.into())),
        ("HintSystem", Value::Bool(false)),
        ("HintIgnore", Value::Bool(false)),
        ("ReadOnly", Value::Bool(false)),
    ]
}

struct Fixture {
    objects: FixtureObjects,
    path: PathBuf,
    size: u64,
    mismatch: bool,
    mounted: bool,
}

impl Fixture {
    fn new(path: PathBuf, mismatch: bool) -> io::Result<Self> {
        let size = path.metadata()?.len();
        let mut objects = FixtureObjects::new(ROOT);
        objects
            .insert(SYSTEM, DRIVE, drive("System drive"))
            .insert(
                SYSTEM_BLOCK,
                BLOCK,
                block(SYSTEM, Path::new("/dev/fixture-system"), size),
            )
            .insert(
                SYSTEM_BLOCK,
                FS,
                [("MountPoints", mounts(Some(Path::new("/home"))))],
            )
            .insert(SMALL, DRIVE, drive("Tiny drive"))
            .insert(
                SMALL_BLOCK,
                BLOCK,
                block(SMALL, Path::new("/dev/fixture-small"), 512),
            );

        Ok(Self {
            objects,
            path,
            size,
            mismatch,
            mounted: true,
        })
    }

    fn control(&mut self, bus: &mut Connection, command: &str) -> io::Result<()> {
        match command {
            "add" => {
                bus.send(self.objects.add(TARGET, DRIVE, drive("Test drive")))?;
                bus.send(self.objects.add(
                    DEVICE,
                    FS,
                    [("MountPoints", mounts(Some(Path::new("/run/media/fixture"))))],
                ))?;
                bus.send(
                    self.objects
                        .add(DEVICE, BLOCK, block(TARGET, &self.path, self.size)),
                )?;
            }
            "unplug" => {
                bus.send(
                    self.objects
                        .remove(TARGET, DRIVE)
                        .expect("target was added"),
                )?;
                bus.send(
                    self.objects
                        .remove(DEVICE, BLOCK)
                        .expect("target block was added"),
                )?;
            }
            _ => panic!("Unknown fixture control {command}"),
        }

        Ok(())
    }

    fn handle(&mut self, bus: &mut Connection, call: &Message) -> io::Result<()> {
        if let Some(reply) = self.objects.reply(call) {
            return bus.send(reply).map(|_| ());
        }

        let reply = match (call.member.as_deref(), call.path.as_deref()) {
            (Some("Unmount"), Some(DEVICE)) => {
                assert!(self.mounted);
                self.mounted = false;
                bus.send(self.objects.set(DEVICE, FS, "MountPoints", mounts(None))?)?;
                println!("unmounted");
                call.reply(vec![])
            }
            (Some("OpenDevice"), Some(DEVICE)) => {
                assert!(!self.mounted);
                assert_eq!(
                    call.body,
                    [
                        Value::String("rw".into()),
                        Value::dict_sv([("flags".into(), Value::I32(OPEN_EXCLUSIVE))]),
                    ]
                );
                let info = self.path.metadata()?;
                assert!(info.is_file());
                let fd = OpenOptions::new()
                    .read(true)
                    .write(true)
                    .append(self.mismatch)
                    .open(&self.path)?;
                let mut reply = call.reply(vec![Value::Fd(0)]);
                reply.fds.push(Arc::new(fd.into()));
                println!("opened");
                reply
            }
            (Some("PowerOff"), Some(TARGET)) => {
                assert!(!self.mounted);
                self.control(bus, "unplug")?;
                call.reply(vec![])
            }
            _ => panic!("Unexpected UDisks2 call: {:?} {:?}", call.member, call.path),
        };

        bus.send(reply)?;

        Ok(())
    }
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().expect("target regular file"));
    let mut fixture = Fixture::new(path, args.next().is_some_and(|mode| mode == "mismatch"))?;
    let mut bus = Connection::connect_with_fds(
        &std::env::var("DBUS_SESSION_BUS_ADDRESS").map_err(io::Error::other)?,
    )?;
    let mut ownership = own_name(&mut bus, "org.freedesktop.UDisks2", DO_NOT_QUEUE)?;
    let input = io::stdin();
    let mut lines = input.lock().lines();
    let poll = Poll::new()?;
    poll.watch(bus.as_fd(), 0)?;
    poll.watch(input.as_fd(), 1)?;

    loop {
        poll.interest(bus.as_fd(), 0, true, bus.wants_write())?;

        if poll.wait()? == 1 {
            let Some(command) = lines.next() else {
                return Ok(());
            };

            fixture.control(&mut bus, command?.trim())?;
            continue;
        }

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
