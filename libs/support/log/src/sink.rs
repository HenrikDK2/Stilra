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
    recent: VecDeque<String>,
    pending: Vec<String>,
    failure: Option<io::ErrorKind>,
}

impl Sink {
    pub(super) fn new(
        component: &'static str,
        directory: Option<PathBuf>,
        dropped: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            component,
            directory,
            dropped,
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
                self.flush();
                let _ = done.send(());
            }
            Message::Crash(detail, time, done) => {
                self.flush();
                let _ = writeln!(io::stderr(), "{}: {detail}", self.component);

                match self.write_crash(&detail, time) {
                    Ok(path) => {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: crash report {}",
                            self.component,
                            path.display()
                        );
                    }
                    Err(error) => {
                        let _ = writeln!(
                            io::stderr(),
                            "{}: cannot write crash report: {error}",
                            self.component
                        );
                    }
                }

                let _ = done.send(());
            }
        }
    }

    fn flush(&mut self) {
        let dropped = self.dropped.swap(0, Ordering::Relaxed);

        if dropped != 0 {
            self.pending.push(format!(
                "wall={} mono_ns={} pid={} level=Warn component={} \
                 category=logger dropped={dropped} msg=log queue full or flush unconfirmed\n",
                super::wall().as_secs(),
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
                let _ = stderr.write_all(line.as_bytes());
            }
        }

        match self.append() {
            Ok(()) => self.failure = None,
            Err(error) if self.failure != Some(error.kind()) => {
                let _ = writeln!(
                    io::stderr(),
                    "{}: local log unavailable: {error}",
                    self.component
                );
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
