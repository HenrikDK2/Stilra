//! FileChooser backend. The desktop portal remains responsible for document grants.

use std::{
    collections::BTreeMap,
    io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

use stilra_dbus::{Connection, DO_NOT_QUEUE, Kind, Message, NameWatch, Ownership, Value, own_name};
use stilra_file_uri as file_uri;
use stilra_sys::event::Poll;

use super::{PendingPicker, PickerOutcome};

mod request;
mod work;

pub(super) const REPLY_ENV: &str = "STILRA_FILES_PORTAL_REPLY";

/// Writes the selected filter after the paths when replying to the portal service.
pub fn reply_paths(
    paths: &[std::path::PathBuf],
    filter: usize,
    mut output: impl io::Write,
) -> io::Result<()> {
    super::PickerRequest::reply(paths, &mut output)?;

    if !paths.is_empty() && std::env::var_os(REPLY_ENV).is_some() {
        write!(output, "{filter}\0")?;
    }

    output.flush()
}

const FRONTEND: &str = "org.freedesktop.portal.Desktop";
const NAME: &str = "org.freedesktop.impl.portal.desktop.files";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const CHOOSER: &str = "org.freedesktop.impl.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";
const BUS: u64 = 0;
/// Maximum concurrent `stilra-files` picker processes spawned by the portal backend.
const MAX_CONCURRENT_PICKERS: usize = 8;

struct Job {
    handle: String,
    call: Message,
    picker: PendingPicker,
    selection: request::Selection,
    mode: super::Mode,
    checking: Option<work::Work>,
}

/// Serve FileChooser requests using the given Files executable in picker mode.
pub fn serve(executable: &Path) -> io::Result<()> {
    match run(executable) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof
                    | io::ErrorKind::BrokenPipe
                    | io::ErrorKind::ConnectionReset
            ) =>
        {
            Ok(())
        }

        result => result,
    }
}

fn run(executable: &Path) -> io::Result<()> {
    let mut bus = Connection::session_activation()?;
    let mut frontend = NameWatch::name(&mut bus, FRONTEND)?;
    let mut name = own_name(&mut bus, NAME, DO_NOT_QUEUE)?;
    let mut backend = Backend {
        executable,
        bus,
        poll: Poll::new()?,
        jobs: BTreeMap::new(),
        next: 1,
        workers: work::Pool::default(),
    };

    loop {
        let bus = &backend.bus;
        backend
            .poll
            .watch_service(bus.as_fd(), BUS, true, bus.wants_write(), false)?;
        let token = backend.poll.wait()?;

        if token != BUS {
            backend.advance(token)?;
            continue;
        }

        backend.bus.flush()?;

        for call in backend.bus.poll_read()? {
            if matches!(
                name.handle(&call),
                Some(Ownership::Lost | Ownership::Denied)
            ) {
                return Ok(());
            }

            if frontend.handle(&mut backend.bus, &call)?.is_some() {
                backend.jobs.clear();
            }

            if call.kind == Kind::Call && name.owned() {
                let authorized = frontend
                    .owner(FRONTEND)
                    .is_some_and(|owner| call.sender.as_deref() == Some(owner));
                backend.answer(call, authorized)?;
            }
        }
    }
}

/// The pickers that run for the desktop portal.
struct Backend<'a> {
    executable: &'a Path,
    bus: Connection,
    poll: Poll,
    /// By the poll token of the picker, later of its path check.
    jobs: BTreeMap<u64, Job>,
    next: u64,
    workers: work::Pool,
}

impl Backend<'_> {
    /// Handle one method call; `authorized` when the desktop portal itself sent it.
    fn answer(&mut self, call: Message, authorized: bool) -> io::Result<()> {
        match (call.interface.as_deref(), call.member.as_deref()) {
            (Some(REQUEST), Some("Close")) if authorized => self.close(&call),
            (Some(CHOOSER), Some(_)) if authorized && call.path.as_deref() == Some(DESKTOP) => {
                self.choose(call)
            }
            _ => self
                .bus
                .send(call.error(
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "Unknown FileChooser method",
                ))
                .map(drop),
        }
    }

    /// End the picker whose request object `call` addresses.
    fn close(&mut self, call: &Message) -> io::Result<()> {
        let closed = self
            .jobs
            .extract_if(.., |_, job| {
                Some(job.handle.as_str()) == call.path.as_deref()
            })
            .next();

        if let Some((_, job)) = closed {
            self.bus.send(response(&job.call, 1, []))?;
        }

        self.bus.send(call.reply(vec![])).map(drop)
    }

    /// Open a picker for `call`, or refuse it.
    fn choose(&mut self, call: Message) -> io::Result<()> {
        let Some((handle, mode, selection, picker)) = self.start(&call) else {
            return self.bus.send(response(&call, 2, [])).map(drop);
        };

        self.poll.watch(picker.as_fd(), self.next)?;
        self.jobs.insert(
            self.next,
            Job {
                handle,
                call,
                picker,
                selection,
                mode,
                checking: None,
            },
        );
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| io::Error::other("FileChooser request limit"))?;

        Ok(())
    }

    fn start(
        &self,
        call: &Message,
    ) -> Option<(String, super::Mode, request::Selection, PendingPicker)> {
        let (handle, request, selection) = request::decode(call.member.as_deref()?, &call.body)?;

        if !can_accept_job(self.jobs.values().map(|job| job.handle.as_str()), &handle) {
            return None;
        }

        let picker = request.spawn_inner(self.executable, true).ok()?;

        Some((handle, request.mode, selection, picker))
    }

    /// The picker of `token` answered, or the check of its paths finished.
    fn advance(&mut self, token: u64) -> io::Result<()> {
        let Some(job) = self.jobs.get_mut(&token) else {
            return Ok(());
        };

        let outcome = if let Some(work) = &job.checking {
            work.result()
                .map(|paths| Some(PickerOutcome::Selected(paths)))
        } else {
            match job.picker.read_ready() {
                Ok(Some(PickerOutcome::Selected(paths))) => {
                    self.poll.unwatch(job.picker.as_fd())?;

                    match job.check(paths, &self.workers) {
                        Ok(done) => return self.poll.watch(done, token),
                        Err(error) => Err(error),
                    }
                }
                other => other,
            }
        };

        let (status, results) = match outcome {
            Ok(None) => return Ok(()),
            Ok(Some(PickerOutcome::Cancelled)) => (1, vec![]),
            Ok(Some(PickerOutcome::Selected(paths))) if !paths.is_empty() => {
                (0, job.results(&paths))
            }
            Ok(Some(PickerOutcome::Selected(_))) | Err(_) => (2, vec![]),
        };

        let reply = response(&job.call, status, results);
        self.jobs.remove(&token);
        self.bus.send(reply).map(drop)
    }
}

impl Job {
    /// Resolve the selected `paths` on a worker; the descriptor becomes readable when done.
    fn check(&mut self, paths: Vec<PathBuf>, workers: &work::Pool) -> io::Result<BorrowedFd<'_>> {
        let mode = self.mode;
        let names = self.selection.take_names();
        let work = workers.start(move |cancel| {
            names.resolve(mode, paths, || {
                cancel.load(std::sync::atomic::Ordering::Acquire)
            })
        })?;

        Ok(self.checking.insert(work).done.as_fd())
    }

    /// What the portal passes on to the application.
    fn results(&self, paths: &[PathBuf]) -> Vec<(String, Value)> {
        let uris = paths
            .iter()
            .map(|path| Value::String(file_uri::encode(path)))
            .collect();
        let mut results = vec![
            (
                "uris".to_owned(),
                Value::Array(Value::String(String::new()).ty(), uris),
            ),
            ("writable".to_owned(), Value::Bool(true)),
        ];

        if let Some(filter) = self
            .picker
            .filter
            .and_then(|index| index.checked_sub(1))
            .and_then(|index| self.selection.filters.get(index))
        {
            results.push(("current_filter".to_owned(), filter.clone()));
        }

        results
    }
}

fn can_accept_job<'a>(handles: impl Iterator<Item = &'a str>, handle: &str) -> bool {
    let mut count = 0usize;
    for existing in handles {
        count += 1;
        if existing == handle || count >= MAX_CONCURRENT_PICKERS {
            return false;
        }
    }
    true
}

fn response(
    call: &Message,
    status: u32,
    results: impl IntoIterator<Item = (String, Value)>,
) -> Message {
    call.reply(vec![Value::U32(status), Value::dict_sv(results)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_handles_and_over_concurrent_picker_cap() {
        let handles: Vec<String> = (0..MAX_CONCURRENT_PICKERS - 1)
            .map(|i| format!("/org/freedesktop/portal/desktop/request/1/t{i}"))
            .collect();
        assert!(can_accept_job(
            handles.iter().map(String::as_str),
            "/org/freedesktop/portal/desktop/request/1/new"
        ));
        assert!(!can_accept_job(
            handles.iter().map(String::as_str),
            &handles[0]
        ));

        let full: Vec<String> = (0..MAX_CONCURRENT_PICKERS)
            .map(|i| format!("/org/freedesktop/portal/desktop/request/1/t{i}"))
            .collect();
        assert!(!can_accept_job(
            full.iter().map(String::as_str),
            "/org/freedesktop/portal/desktop/request/1/cap_plus_one"
        ));
    }
}
