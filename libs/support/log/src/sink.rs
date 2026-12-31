use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::{self, BufWriter, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, Sender, TryRecvError},
    },
};

use super::repeat::{RepeatGate, format_suppressed_line};

const HISTORY_LINES: usize = 64;

pub(super) enum Message {
    Line(String, bool),
    Flush(Sender<()>),
    Crash(String, u128, Sender<()>),
}

pub(super) struct Sink {
    component: &'static str,
    directory: Option<PathBuf>,
    dropped: Arc<AtomicUsize>,
    repeat_gate: Arc<RepeatGate>,
    recent: VecDeque<String>,
    pending: Vec<String>,
    failure: Option<io::ErrorKind>,
}

impl Sink {
    pub(super) fn new(
        component: &'static str,
        directory: Option<PathBuf>,
        dropped: Arc<AtomicUsize>,
        repeat_gate: Arc<RepeatGate>,
    ) -> Self {
        Self {
            component,
            directory,
            dropped,
            repeat_gate,
            recent: VecDeque::with_capacity(HISTORY_LINES),
            pending: Vec::new(),
            failure: None,
        }
    }

    pub(super) fn run(mut self, receiver: Receiver<Message>) {
        while let Ok(message) = receiver.recv() {
            self.handle(message);

            for _ in 1..super::QUEUE_SIZE {
                match receiver.try_recv() {
                    Ok(message) => self.handle(message),
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }

            self.flush();
        }
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Line(line, urgent) => {
                self.pending.push(line);

                if urgent {
                    self.flush();
                }
            }
            Message::Flush(done) => {
                self.flush_suppressed();
                self.flush();
                let _sent = done.send(()).is_ok();
            }
            Message::Crash(detail, time, done) => {
                self.flush_suppressed();
                self.flush();
                let _ok = writeln!(io::stderr(), "{}: {detail}", self.component).is_ok();

                match self.write_crash(&detail, time) {
                    Ok(path) => {
                        let _ok = writeln!(
                            io::stderr(),
                            "{}: crash report {}",
                            self.component,
                            path.display()
                        )
                        .is_ok();
                    }
                    Err(error) => {
                        let _ok = writeln!(
                            io::stderr(),
                            "{}: cannot write crash report: {error}",
                            self.component
                        )
                        .is_ok();
                    }
                }

                let _sent = done.send(()).is_ok();
            }
        }
    }

    fn flush_suppressed(&mut self) {
        if let Some(summary) = self.repeat_gate.take_suppressed() {
            let line = format_suppressed_line(
                self.component,
                summary,
                stilra_sys_runtime::time::monotonic_ns(),
            );
            self.pending.push(line);
        }
    }

    fn flush(&mut self) {
        let dropped = self.dropped.swap(0, Ordering::Relaxed);

        if dropped != 0 {
            self.pending.push(format!(
                "wall={} mono_ns={} pid={} level=Warn component={} \
                 category=logger dropped={dropped} msg=log queue full or flush unconfirmed\n",
                crate::emit::wall().as_secs(),
                stilra_sys_runtime::time::monotonic_ns(),
                std::process::id(),
                self.component
            ));
        }

        if self.pending.is_empty() {
            return;
        }

        {
            let mut stderr = io::stderr().lock();

            for line in &self.pending {
                let _ok = stderr.write_all(line.as_bytes()).is_ok();
            }
        }

        match self.append() {
            Ok(()) => self.failure = None,
            Err(error) if self.failure != Some(error.kind()) => {
                let _ok = writeln!(
                    io::stderr(),
                    "{}: local log unavailable: {error}",
                    self.component
                )
                .is_ok();
                self.failure = Some(error.kind());
            }
            Err(_) => {}
        }

        for line in self.pending.drain(..) {
            if self.recent.len() == HISTORY_LINES {
                self.recent.pop_front();
            }

            self.recent.push_back(line);
        }
    }

    fn directory(&self) -> io::Result<&Path> {
        let path = self
            .directory
            .as_deref()
            .ok_or_else(|| io::Error::other("no state directory"))?;
        super::rotation::create_directory(path)?;

        Ok(path)
    }

    fn append(&self) -> io::Result<()> {
        super::rotation::append(
            self.directory()?,
            self.component,
            self.pending.iter().map(|line| line.as_bytes()),
        )
    }

    fn write_crash(&self, detail: &str, time: u128) -> io::Result<PathBuf> {
        let path = self.directory()?.join(format!(
            "crash-{}-{time}-{}.log",
            self.component,
            std::process::id()
        ));
        let mut file = BufWriter::new(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)?,
        );
        writeln!(file, "{detail}\nRecent log records:")?;

        for line in &self.recent {
            file.write_all(line.as_bytes())?;
        }

        file.flush()?;

        Ok(path)
    }
}
