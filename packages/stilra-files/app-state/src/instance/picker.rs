use std::{os::fd::BorrowedFd, path::PathBuf};

use stilra_sys::event::{Poll, SignalEvent};

use super::{FIRST_WINDOW, Result, SIGNAL};

pub fn picker_poll(window: BorrowedFd<'_>, signals: BorrowedFd<'_>) -> Result<Poll> {
    let poll = Poll::new()?;
    poll.watch(window, FIRST_WINDOW)?;
    poll.watch(signals, SIGNAL)?;
    Ok(poll)
}

pub fn stop_requested(mut read: impl FnMut() -> Result<Option<SignalEvent>>) -> Result<bool> {
    let mut stop = false;
    while let Some(signal) = read()? {
        stop |= signal == SignalEvent::Stop;
    }
    Ok(stop)
}

pub fn finish_picker<E: std::fmt::Display>(
    paths: &[PathBuf],
    filter: usize,
    writer: impl std::io::Write,
    save_widths: impl FnOnce() -> std::result::Result<(), E>,
) -> Result<()> {
    stilra_desktop_picker::file_picker::portal::reply_paths(paths, filter, writer)?;
    if let Err(error) = save_widths() {
        stilra_log::warn!("config", "files: could not save picker widths: {error}");
    }
    Ok(())
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn accepted_paths_survive_width_failure() {
    let mut output = Vec::new();
    let mut attempted = false;
    finish_picker(&["/tmp/a".into(), "/tmp/b".into()], 2, &mut output, || {
        attempted = true;
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    })
    .unwrap();
    assert!(attempted);
    assert!(output.starts_with(b"/tmp/a\0/tmp/b\0"));
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn picker_poll_wakes_and_drains_stop_alongside_window_events() {
    use std::{
        io::{ErrorKind, Read, Write},
        os::{fd::AsFd, unix::net::UnixStream},
    };
    let (mut window, mut sender) = UnixStream::pair().unwrap();
    let (mut signals, mut source) = UnixStream::pair().unwrap();
    signals.set_nonblocking(true).unwrap();
    let poll = picker_poll(window.as_fd(), signals.as_fd()).unwrap();
    for busy in [false, true] {
        if busy {
            sender.write_all(b"w").unwrap();
        }

        source.write_all(b"csc").unwrap();
        let mut ready = poll.try_wait().unwrap();
        if ready == Some(FIRST_WINDOW) {
            window.read_exact(&mut [0]).unwrap();
            ready = poll.try_wait().unwrap();
        } else if busy {
            window.read_exact(&mut [0]).unwrap();
        }

        assert_eq!(ready, Some(SIGNAL));
        assert!(
            stop_requested(|| {
                let mut byte = [0];
                match signals.read_exact(&mut byte) {
                    Ok(()) => Ok(Some(if byte[0] == b's' {
                        SignalEvent::Stop
                    } else {
                        SignalEvent::Child
                    })),
                    Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(None),
                    Err(error) => Err(error),
                }
            })
            .unwrap()
        );
        assert_eq!(poll.try_wait().unwrap(), None);
    }
}
