mod operation;

use std::{
    fs::File,
    io,
    os::fd::{AsFd, BorrowedFd},
    path::PathBuf,
    sync::{Arc, mpsc},
};

use stilra_dbus::{Connection, Message};
use stilra_disk_image::{Cancel, Image};
use stilra_sys::event::Poll;

use super::{Request, Sender, Target, Update, targets::targets};
use crate::Client;
use operation::Operation;

const BUS: u64 = 0;
const REQUEST: u64 = 1;
const CANCEL: u64 = 2;
const SHUTDOWN: u64 = 3;
const MOUNTS: u64 = 4;

pub(super) fn run(
    path: PathBuf,
    cancel: &Cancel,
    shutdown: BorrowedFd<'_>,
    commands: Sender<Request>,
    requests: mpsc::Receiver<Request>,
    updates: &Sender<Update>,
) -> io::Result<()> {
    let mut bus = Connection::system_with_fds()?;
    let client = Client::attach(&mut bus)?;
    let poll = Poll::new()?;
    let mounts = File::open("/proc/self/mountinfo")?;
    poll.watch_service(mounts.as_fd(), MOUNTS, false, false, true)?;
    poll.watch_service(bus.as_fd(), BUS, true, bus.wants_write(), false)?;
    poll.watch(commands.wake.as_fd(), REQUEST)?;
    poll.watch(cancel.as_fd(), CANCEL)?;
    poll.watch(shutdown, SHUTDOWN)?;
    let prepare = commands.clone();
    let prepare_cancel = cancel.clone();
    std::thread::Builder::new()
        .name("flash-image".into())
        .spawn(move || {
            prepare.send(Request::Prepared(Image::open(&path, &prepare_cancel)));
        })?;
    let mut service = Worker {
        bus,
        client,
        cancel,
        commands,
        updates,
        image: None,
        targets: Vec::new(),
        operation: None,
    };

    loop {
        match poll.wait()? {
            BUS => service.bus_ready()?,
            MOUNTS => service.refresh()?,
            CANCEL => {
                poll.unwatch(cancel.as_fd())?;

                if !service.operation.as_ref().is_some_and(|job| job.writing) {
                    service.updates.send(Update::Cancelled);
                    break;
                }
            }
            SHUTDOWN => break,
            REQUEST => {
                service.commands.wake.read()?;

                for request in requests.try_iter() {
                    if let Err(error) = service.request(request) {
                        service.fail(error.to_string());
                    }
                }
            }
            _ => unreachable!("no other token is watched"),
        }

        poll.interest(service.bus.as_fd(), BUS, true, service.bus.wants_write())?;
    }

    Ok(())
}

struct Worker<'a> {
    bus: Connection,
    client: Client,
    cancel: &'a Cancel,
    commands: Sender<Request>,
    updates: &'a Sender<Update>,
    image: Option<Arc<Image>>,
    targets: Vec<Target>,
    operation: Option<Operation>,
}

impl Drop for Worker<'_> {
    fn drop(&mut self) {
        self.cancel.request();
    }
}

impl Worker<'_> {
    fn bus_ready(&mut self) -> io::Result<()> {
        self.bus.flush()?;

        for mut message in self.bus.poll_read()? {
            if self
                .client
                .mirror
                .dispatch(&mut self.bus, &mut message, |_, _| {})?
            {
                self.refresh()?;
            }

            if let Err(error) = self.reply(message) {
                self.fail(error.to_string());
            }
        }

        Ok(())
    }

    fn refresh(&mut self) -> io::Result<()> {
        let mirror = &self.client.mirror;
        let drives = targets(mirror.objects(), mirror.generation())?;

        if drives != self.targets {
            self.updates.send(Update::Targets(drives.clone()));
            self.targets = drives;
        }

        if let Some(operation) = &mut self.operation
            && !operation.ejecting
            && !operation.present(mirror)
        {
            if operation.writing {
                operation.unplugged = true;
                self.cancel.request();
            } else {
                self.fail("Target drive was unplugged".into());
            }
        }

        Ok(())
    }

    fn request(&mut self, request: Request) -> io::Result<()> {
        match request {
            Request::Prepared(result) if self.cancel.check().is_ok() => {
                let image = result?;
                self.updates.send(Update::ImageReady(image.size()));
                self.image = Some(Arc::new(image));
            }
            Request::Written(result) => {
                self.bus_ready()?;
                let disconnected = self.operation.take().is_some_and(|job| job.unplugged);

                if disconnected {
                    self.fail("Target drive was unplugged".into());
                } else if self.cancel.check().is_err() {
                    self.updates.send(Update::Cancelled);
                } else {
                    result?;
                    self.updates.send(Update::Done);
                }
            }
            Request::Flash(target) if self.operation.is_none() && self.cancel.check().is_ok() => {
                let image = self
                    .image
                    .as_ref()
                    .ok_or_else(|| io::Error::other("Image is still loading"))?;
                self.operation = Some(Operation::flash(target, image));
                self.advance()?;
            }
            Request::Eject(target) if self.operation.is_none() && self.cancel.check().is_ok() => {
                self.operation = Some(Operation::eject(target));
                self.advance()?;
            }
            _ => {}
        }

        Ok(())
    }

    fn advance(&mut self) -> io::Result<()> {
        self.cancel.check()?;
        self.operation
            .as_mut()
            .expect("an operation is running")
            .advance(&mut self.bus, &self.client.mirror)
    }

    fn reply(&mut self, message: Message) -> io::Result<()> {
        let Some(operation) = &mut self.operation else {
            return Ok(());
        };

        if !operation.accepts(&message, &self.client.mirror) {
            return Ok(());
        }

        if message.kind == stilra_dbus::Kind::Error {
            let detail = match message.body.first() {
                Some(stilra_dbus::Value::String(text)) => text.clone(),
                _ => "Disk operation failed".into(),
            };

            return Err(io::Error::other(detail));
        }

        if operation.unmounting() {
            return self.advance();
        }

        self.cancel.check()?;

        if operation.ejecting {
            self.operation = None;
            self.updates.send(Update::Ejected);
        } else {
            let target = operation.take_file(message, &self.client.mirror)?;
            let image = self
                .image
                .as_ref()
                .expect("flashing starts with an image")
                .clone();
            let updates = self.updates.clone();
            let commands = self.commands.clone();
            let cancel = self.cancel.clone();
            std::thread::Builder::new()
                .name("flash-io".into())
                .spawn(move || {
                    let result = image.write_and_verify(target, &cancel, |progress| {
                        updates.send(Update::Progress(progress));
                    });
                    commands.send(Request::Written(result));
                })?;
            operation.writing = true;
        }

        Ok(())
    }

    fn fail(&mut self, message: String) {
        self.operation = None;
        self.updates.send(Update::Failed(message));
    }
}
