//! Optional fprintd verification on the lock client's readiness loop.

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_app::{EventService, Interest};

use stilra_dbus::{Connection, Kind, Message, NameWatch, Value};

const SERVICE: &str = "net.reactivated.Fprint";
const DEVICE: &str = "net.reactivated.Fprint.Device";

enum Step {
    Discover,
    Claim,
    Start,
    Scan,
    Stop,
}

pub struct Fingerprint {
    bus: Connection,
    owners: NameWatch,
    user: String,
    owner: String,
    path: String,
    step: Step,
    serial: u32,
    claimed: bool,
}

pub enum Status {
    Pending,
    Matched,
    Unavailable,
}

impl Fingerprint {
    pub fn open(user: &str) -> io::Result<Self> {
        let mut bus = Connection::system()?;
        let owners = NameWatch::name(&mut bus, SERVICE)?;
        bus.add_match(concat!(
            "type='signal',sender='net.reactivated.Fprint',",
            "interface='net.reactivated.Fprint.Device',member='VerifyStatus'",
        ))?;
        let serial = bus.send(Message::call(
            SERVICE,
            "/net/reactivated/Fprint/Manager",
            "net.reactivated.Fprint.Manager",
            "GetDefaultDevice",
            Vec::new(),
        ))?;

        Ok(Self {
            bus,
            owners,
            user: user.into(),
            owner: String::new(),
            path: String::new(),
            step: Step::Discover,
            serial,
            claimed: false,
        })
    }

    fn dispatch(&mut self) -> io::Result<Status> {
        self.bus.flush()?;

        for message in self.bus.poll_read()? {
            self.owners.handle(&mut self.bus, &message)?;

            if !self.owner.is_empty() && self.owners.owner(SERVICE) != Some(&self.owner) {
                return Ok(Status::Unavailable);
            }

            let status = self.handle(message)?;

            if !matches!(status, Status::Pending) {
                return Ok(status);
            }
        }

        Ok(Status::Pending)
    }

    fn handle(&mut self, message: Message) -> io::Result<Status> {
        if message.kind == Kind::Signal {
            return self.verify_status(&message);
        }

        if message.reply_serial != Some(self.serial)
            || message.sender.as_deref() != self.owners.owner(SERVICE)
                && !(message.kind == Kind::Error
                    && message.sender.as_deref() == Some("org.freedesktop.DBus"))
        {
            return Ok(Status::Pending);
        }

        if message.kind != Kind::Return {
            return Ok(Status::Unavailable);
        }

        match self.step {
            Step::Discover => {
                let (Some(owner), [Value::Path(path)]) = (message.sender, message.body.as_slice())
                else {
                    return Ok(Status::Unavailable);
                };
                self.owner = owner;
                self.path = path.clone();
                let user = std::mem::take(&mut self.user);
                self.call(Step::Claim, "Claim", vec![Value::String(user)])?;
            }
            Step::Claim => {
                self.claimed = true;
                self.start()?;
            }
            Step::Start => self.step = Step::Scan,
            Step::Stop => self.start()?,
            Step::Scan => {}
        }

        Ok(Status::Pending)
    }

    fn verify_status(&mut self, message: &Message) -> io::Result<Status> {
        if !matches!(self.step, Step::Start | Step::Scan)
            || message.sender.as_deref() != Some(&self.owner)
            || message.path.as_deref() != Some(&self.path)
            || message.interface.as_deref() != Some(DEVICE)
            || message.member.as_deref() != Some("VerifyStatus")
        {
            return Ok(Status::Pending);
        }

        match message.body.as_slice() {
            [Value::String(result), Value::Bool(true)] if result == "verify-match" => {
                return Ok(Status::Matched);
            }
            [Value::String(result), Value::Bool(true)] if result == "verify-no-match" => {
                self.call(Step::Stop, "VerifyStop", Vec::new())?;
            }
            [_, Value::Bool(true)] => return Ok(Status::Unavailable),
            _ => {}
        }

        Ok(Status::Pending)
    }

    fn start(&mut self) -> io::Result<()> {
        self.call(
            Step::Start,
            "VerifyStart",
            vec![Value::String("any".into())],
        )
    }

    fn call(&mut self, step: Step, member: &str, args: Vec<Value>) -> io::Result<()> {
        self.serial =
            self.bus
                .send(Message::call(&self.owner, &self.path, DEVICE, member, args))?;
        self.step = step;

        Ok(())
    }
}

impl Drop for Fingerprint {
    fn drop(&mut self) {
        if self.claimed {
            let _ = self.call(Step::Stop, "VerifyStop", Vec::new());
            let _ = self.call(Step::Stop, "Release", Vec::new());
        }
    }
}

/// Remove the fd and release the device when verification becomes unavailable.
pub struct Verification(pub Option<Fingerprint>);

impl EventService for Verification {
    type Event = ();
    fn interests(&self, visit: &mut dyn FnMut(u32, BorrowedFd<'_>, Interest)) {
        if let Some(reader) = &self.0 {
            visit(
                0,
                reader.bus.as_fd(),
                Interest {
                    writable: reader.bus.wants_write(),
                    ..Interest::READ
                },
            );
        }
    }

    fn ready(&mut self, _: u32) -> io::Result<Option<()>> {
        if let Some(reader) = &mut self.0 {
            match reader.dispatch() {
                Ok(Status::Matched) => return Ok(Some(())),
                Ok(Status::Pending) => {}
                _ => self.0 = None,
            }
        }

        Ok(None)
    }
}
