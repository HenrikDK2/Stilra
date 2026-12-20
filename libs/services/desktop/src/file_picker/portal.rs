//! FileChooser backend. The desktop portal remains responsible for document grants.

use std::{collections::BTreeMap, io, os::fd::AsFd, path::Path};

use stilra_dbus::{Connection, DO_NOT_QUEUE, Kind, Message, NameWatch, Ownership, Value, own_name};
use stilra_os::file_uri;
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
    let poll = Poll::new()?;
    let mut jobs = BTreeMap::<u64, Job>::new();
    let mut next = 1u64;
    let workers = work::Pool::default();

    loop {
        poll.watch_service(bus.as_fd(), BUS, true, bus.wants_write(), false)?;
        let token = poll.wait()?;

        if token != BUS {
            finish(&mut jobs, token, &mut bus, &poll, &workers)?;
            continue;
        }

        bus.flush()?;

        for call in bus.poll_read()? {
            if matches!(
                name.handle(&call),
                Some(Ownership::Lost | Ownership::Denied)
            ) {
                return Ok(());
            }

            if frontend.handle(&mut bus, &call)?.is_some() {
                jobs.clear();
            }

            if call.kind != Kind::Call || !name.owned() {
                continue;
            }

            let authorized = frontend
                .owner(FRONTEND)
                .is_some_and(|owner| call.sender.as_deref() == Some(owner));
            match (call.interface.as_deref(), call.member.as_deref()) {
                (Some(REQUEST), Some("Close")) if authorized => {
                    if let Some(token) = jobs.iter().find_map(|(&token, job)| {
                        (Some(job.handle.as_str()) == call.path.as_deref()).then_some(token)
                    }) && let Some(job) = jobs.remove(&token)
                    {
                        bus.send(response(&job.call, 1, []))?;
                    }

                    bus.send(call.reply(vec![]))?;
                }
                (Some(CHOOSER), Some(method))
                    if authorized && call.path.as_deref() == Some(DESKTOP) =>
                {
                    if jobs.len() >= MAX_CONCURRENT_PICKERS {
                        bus.send(response(&call, 2, []))?;
                        continue;
                    }

                    let Some((handle, request, selection)) = request::decode(method, &call.body)
                    else {
                        bus.send(response(&call, 2, []))?;
                        continue;
                    };

                    if !can_accept_job(jobs.values().map(|job| job.handle.as_str()), &handle) {
                        bus.send(response(&call, 2, []))?;
                        continue;
                    }

                    match request.spawn_inner(executable, true) {
                        Ok(picker) => {
                            poll.watch(picker.as_fd(), next)?;
                            jobs.insert(
                                next,
                                Job {
                                    handle,
                                    call,
                                    picker,
                                    selection,
                                    mode: request.mode,
                                    checking: None,
                                },
                            );
                            next = next
                                .checked_add(1)
                                .ok_or_else(|| io::Error::other("FileChooser request limit"))?;
                        }
                        Err(_) => {
                            bus.send(response(&call, 2, []))?;
                        }
                    }
                }

                _ => {
                    bus.send(call.error(
                        "org.freedesktop.DBus.Error.UnknownMethod",
                        "Unknown FileChooser method",
                    ))?;
                }
            }
        }
    }
}

fn finish(
    jobs: &mut BTreeMap<u64, Job>,
    token: u64,
    bus: &mut Connection,
    poll: &Poll,
    workers: &work::Pool,
) -> io::Result<()> {
    let Some(job) = jobs.get_mut(&token) else {
        return Ok(());
    };

    let outcome = if let Some(work) = &job.checking {
        work.result()
            .map(|paths| Some(PickerOutcome::Selected(paths)))
    } else {
        match job.picker.read_ready() {
            Ok(Some(PickerOutcome::Selected(paths))) => {
                poll.unwatch(job.picker.as_fd())?;
                let mode = job.mode;
                let names = job.selection.take_names();
                match workers.start(move |cancel| {
                    names.resolve(mode, paths, || {
                        cancel.load(std::sync::atomic::Ordering::Acquire)
                    })
                }) {
                    Ok(work) => {
                        poll.watch(work.done.as_fd(), token)?;
                        job.checking = Some(work);
                        return Ok(());
                    }
                    Err(error) => Err(error),
                }
            }
            other => other,
        }
    };
    let (status, results) = match outcome {
        Ok(None) => return Ok(()),
        Ok(Some(PickerOutcome::Cancelled)) => (1, vec![]),
        Ok(Some(PickerOutcome::Selected(paths))) => {
            let uris = paths
                .into_iter()
                .map(|path| Value::String(file_uri::encode(&path)))
                .collect::<Vec<_>>();
            if uris.is_empty() {
                (2, vec![])
            } else {
                let mut results = vec![(
                    "uris".to_owned(),
                    Value::Array(Value::String(String::new()).ty(), uris),
                )];
                results.push(("writable".to_owned(), Value::Bool(true)));

                if let Some(filter) = job
                    .picker
                    .filter
                    .and_then(|index| index.checked_sub(1))
                    .and_then(|index| job.selection.filters.get(index))
                {
                    results.push(("current_filter".to_owned(), filter.clone()));
                }

                (0, results)
            }
        }
        Err(_) => (2, vec![]),
    };

    let reply = response(&job.call, status, results);
    jobs.remove(&token);
    bus.send(reply)?;

    Ok(())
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
