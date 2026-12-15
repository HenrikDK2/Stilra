//! Bounded runs of the archive tools that read an AppImage.
//!
//! The archive is handed over as the open descriptor on the child's stdin, so the tool
//! reads it without a path, never writes to disk (callers pass listing/cat modes and an
//! extraction to stdout), and is killed when its output exceeds the byte bound or the
//! wall-clock bound passes.

use std::{
    fs::File,
    io::{self, Read},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// One lookup can cross several archive links. Never give each tool a fresh timeout.
pub(crate) struct Budget {
    until: Instant,
    remaining: u8,
}

impl Budget {
    pub fn new() -> Self {
        Self {
            until: Instant::now() + TIMEOUT,
            remaining: 16,
        }
    }

    fn next(&mut self) -> Result<Duration, String> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or("too many archive requests")?;
        self.until
            .checked_duration_since(Instant::now())
            .ok_or_else(|| "archive lookup timed out".into())
    }
}

const TIMEOUT: Duration = Duration::from_secs(20);

/// Run `command` over `input`, feeding stdout to `consume`.
///
/// `consume` returns `None` when the output exceeded its byte bound; the child is then
/// killed. The error text is the precise reason, for the log.
pub(crate) fn run<T>(
    budget: &mut Budget,
    mut command: Command,
    input: &File,
    consume: impl FnOnce(&mut dyn Read) -> io::Result<Option<T>>,
) -> Result<T, String> {
    let remaining = budget.next()?;
    let tool = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(input.try_clone().map_err(|error| error.to_string())?)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start {tool}: {error}"))?;
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let diagnostics = thread::spawn(move || {
        let mut text = Vec::new();
        let _ = (&mut stderr).take(4096).read_to_end(&mut text);
        let _ = io::copy(&mut stderr, &mut io::sink());
        String::from_utf8_lossy(&text)
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned()
    });
    let child = Arc::new(Mutex::new(child));
    let timed_out = Arc::new(AtomicBool::new(false));
    let (finished, deadline) = mpsc::channel::<()>();
    let watchdog = {
        let (child, timed_out) = (child.clone(), timed_out.clone());

        thread::spawn(move || {
            if deadline.recv_timeout(remaining) == Err(mpsc::RecvTimeoutError::Timeout) {
                timed_out.store(true, Ordering::SeqCst);
                let _ = child.lock().map(|mut child| child.kill());
            }
        })
    };

    let value = consume(&mut stdout);

    if !matches!(value, Ok(Some(_))) {
        let _ = child.lock().map(|mut child| child.kill());
    }

    drop(stdout);
    let start = Instant::now();

    let status = loop {
        let polled = child.lock().map_err(|_| "tool state poisoned")?.try_wait();

        match polled {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if start.elapsed() < TIMEOUT * 2 => thread::sleep(Duration::from_millis(2)),
            Ok(None) => break Err(format!("{tool} did not exit")),
            Err(error) => break Err(format!("{tool} wait failed: {error}")),
        }
    };

    drop(finished);
    let _ = watchdog.join();
    let line = diagnostics.join().unwrap_or_default();

    if timed_out.load(Ordering::SeqCst) {
        return Err(format!(
            "{tool} exceeded {} s lookup budget",
            TIMEOUT.as_secs()
        ));
    }

    let value = match value {
        Ok(Some(value)) => value,
        Ok(None) => return Err(format!("{tool} output over its byte limit")),
        Err(error) => return Err(format!("{tool} output unreadable: {error}")),
    };

    let status = status?;

    if status.success() {
        Ok(value)
    } else {
        let code = status
            .code()
            .map_or("signal".to_owned(), |code| code.to_string());
        Err(format!("{tool} exit status {code}: {line}"))
    }
}

/// Everything up to `cap` bytes, or `None` when more follows.
pub(crate) fn read_capped(reader: &mut dyn Read, cap: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    reader.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;

    Ok((bytes.len() as u64 <= cap).then_some(bytes))
}
