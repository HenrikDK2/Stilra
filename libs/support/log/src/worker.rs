use std::{
    collections::HashMap,
    io::{self, PipeReader, PipeWriter, Read},
    os::fd::AsFd,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender, TrySendError},
    },
};

use stilra_sys::{event::Poll, eventfd::EventFd};

use super::{
    QUEUE_SIZE, rotation,
    sink::{Message, Sink},
};

const QUEUE: u64 = 0;
const READ_SIZE: usize = 64 * 1024;

/// Return a writer for an application's combined stdout and stderr. The existing
/// log worker drains the other end. Returns `None` with logging uninitialized.
///
/// ```no_run
/// let _logs = stilra_log::init("launcher");
/// let mut command = std::process::Command::new("editor");
/// if let Some(output) = stilra_log::capture_app_output("editor")? {
///     command.stdout(output.try_clone()?).stderr(output);
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn capture_app_output(app_id: &str) -> io::Result<Option<PipeWriter>> {
    let Some(queue) = super::LOGGER
        .get()
        .and_then(|logger| logger.sender.as_ref())
    else {
        return Ok(None);
    };

    let (reader, writer) = io::pipe()?;
    stilra_sys::inherit::nonblocking(&reader)?;
    let mut name = String::new();

    for byte in app_id.bytes() {
        use std::fmt::Write as _;

        let safe = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');

        if safe || (byte == b'.' && !name.is_empty()) {
            name.push(char::from(byte));
        } else {
            let _ = write!(name, "%{byte:02X}");
        }

        if name.len() >= 240 {
            break;
        }
    }

    if name.is_empty() {
        name.push_str("app");
    }

    queue
        .captures
        .send(Capture { name, reader })
        .map_err(io::Error::other)?;
    queue.wake.signal();

    Ok(Some(writer))
}

struct Capture {
    name: String,
    reader: PipeReader,
}

pub(super) struct Queue {
    sender: SyncSender<Message>,
    captures: Sender<Capture>,
    wake: Arc<Wake>,
}

struct Wake {
    fd: EventFd,
    pending: AtomicBool,
}

impl Wake {
    fn signal(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            let _ = self.fd.signal(1);
        }
    }
}

impl Queue {
    pub(super) fn try_send(&self, message: Message) -> Result<(), TrySendError<Message>> {
        self.sender.try_send(message)?;
        self.wake.signal();

        Ok(())
    }

    pub(super) fn send(&self, message: Message) -> Result<(), mpsc::SendError<Message>> {
        self.sender.send(message)?;
        self.wake.signal();

        Ok(())
    }
}

pub(super) fn start(
    component: &'static str,
    directory: Option<PathBuf>,
    dropped: Arc<AtomicUsize>,
) -> io::Result<Queue> {
    let poll = Poll::new()?;
    let wake = Arc::new(Wake {
        fd: EventFd::new(0, false)?,
        pending: AtomicBool::new(false),
    });
    poll.watch(wake.fd.as_fd(), QUEUE)?;
    let (sender, receiver) = mpsc::sync_channel(QUEUE_SIZE);
    let (captures, registrations) = mpsc::channel();
    let worker_wake = Arc::clone(&wake);
    let apps = directory.as_ref().map(|directory| directory.join("apps"));
    let sink = Sink::new(component, directory, dropped);
    let worker = std::thread::Builder::new().name("stilra-log".into());
    stilra_sys::event::spawn_signal_blocked(worker, move || {
        let result = run(&poll, &worker_wake, receiver, registrations, sink, apps);

        if let Err(error) = result {
            eprintln!("{component}: log worker stopped: {error}");
        }
    })?;

    Ok(Queue {
        sender,
        captures,
        wake,
    })
}

fn run(
    poll: &Poll,
    wake: &Wake,
    receiver: Receiver<Message>,
    registrations: Receiver<Capture>,
    mut sink: Sink,
    apps: Option<PathBuf>,
) -> io::Result<()> {
    let mut captures = HashMap::<u64, Capture>::new();
    let mut next = 1;
    let mut buffer = [0; READ_SIZE];
    let mut failure = None;

    loop {
        let token = poll.wait()?;

        if token != QUEUE {
            let capture = captures.get_mut(&token).expect("registered capture");

            if !drain(capture, apps.as_deref(), &mut buffer, &mut failure) {
                captures.remove(&token);
            }

            continue;
        }

        wake.fd.read()?;
        // Clear first so a sender racing with the drain either gets consumed
        // here or leaves the queue readable for the next turn.
        wake.pending.store(false, Ordering::Release);

        for capture in registrations.try_iter() {
            if let Err(error) = poll.watch(capture.reader.as_fd(), next) {
                eprintln!("cannot watch app output for {}: {error}", capture.name);
            } else {
                captures.insert(next, capture);
                next += 1;
            }
        }

        for count in 1..=QUEUE_SIZE {
            match receiver.try_recv() {
                Ok(message) => {
                    if matches!(message, Message::Flush(_)) {
                        captures.retain(|_, capture| {
                            drain(capture, apps.as_deref(), &mut buffer, &mut failure)
                        });
                    }

                    sink.handle(message);
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }

            if count == QUEUE_SIZE {
                wake.signal();
            }
        }

        sink.flush();
    }
}

fn drain(
    capture: &mut Capture,
    apps: Option<&std::path::Path>,
    buffer: &mut [u8],
    failure: &mut Option<io::ErrorKind>,
) -> bool {
    let mut filled = 0;

    let keep = loop {
        if filled == buffer.len() {
            break true;
        }

        match capture.reader.read(&mut buffer[filled..]) {
            Ok(0) => break false,
            Ok(length) => filled += length,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => break true,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                eprintln!("cannot read app output for {}: {error}", capture.name);
                break false;
            }
        }
    };

    if filled != 0 {
        let result = apps
            .ok_or_else(|| io::Error::other("no state directory"))
            .and_then(|path| {
                rotation::create_directory(path)?;
                rotation::append(path, &capture.name, [&buffer[..filled]])
            });

        match result {
            Ok(()) => *failure = None,
            Err(error) if *failure != Some(error.kind()) => {
                eprintln!("cannot save app output for {}: {error}", capture.name);
                *failure = Some(error.kind());
            }
            Err(_) => {}
        }
    }

    keep
}
