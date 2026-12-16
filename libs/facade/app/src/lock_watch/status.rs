//! One-way notifications from the compositor on the managed watcher's stdin.
//! L reserves recovery for the compositor, D confirms a mapped lock surface
//! after the locked scene was presented,
//! U ends that lock. The watcher can never grant access to the desktop.
use super::{Result, Screen, Supervision};
use std::{
    io::{self, Read},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::Mutex,
};

pub(super) fn channel() -> Result<Option<UnixStream>> {
    if std::env::var_os("STILRA_LOCK_STATUS").as_deref() != Some("stdin".as_ref()) {
        return Ok(None);
    }
    let stream = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    stream.set_nonblocking(true)?;
    Ok(Some(stream))
}

/// Drain pending status before consuming child wakeups so a delayed retry
/// cannot start a second lock after supervised recovery has already finished.
pub(super) fn receive(channel: &mut UnixStream, screen: &Mutex<Screen>) -> Result<()> {
    let mut buffer = [0; 64];
    loop {
        let n = match channel.read(&mut buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        let mut state = screen
            .lock()
            .map_err(|_| io::Error::other("lock watcher stopped"))?;
        for &status in &buffer[..n] {
            match status {
                b'L' | b'D' => {
                    state.supervision = Supervision::Managed;
                    state.wanted = false;
                    state.drawn = status == b'D';
                    state.refused_at = None;
                }
                b'U' => {
                    state.supervision = Supervision::Watching;
                    state.drawn = false;
                    state.refused_at = None;
                    state.running = false;
                    state.generation = state.generation.wrapping_add(1);
                }
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }
}

#[test]
fn retry_and_suspend_follow_the_replacement_until_unlock() {
    use std::io::Write;
    let (mut wm, mut watcher) = UnixStream::pair().unwrap();
    watcher.set_nonblocking(true).unwrap();
    let screen = Mutex::new(Screen {
        supervision: Supervision::Watching,
        wanted: true,
        ..Screen::default()
    });
    let event = |wm: &mut UnixStream, watcher: &mut UnixStream, phases: &[u8]| {
        wm.write_all(phases).unwrap();
        receive(watcher, &screen).unwrap();
        let state = screen.lock().unwrap();
        assert!(!state.release_delay(false));
        (
            state.supervision == Supervision::Managed,
            state.wanted,
            state.release_delay(true),
        )
    };
    assert_eq!(event(&mut wm, &mut watcher, b"L"), (true, false, false));
    assert_eq!(event(&mut wm, &mut watcher, b"D"), (true, false, true));
    assert_eq!(event(&mut wm, &mut watcher, b"L"), (true, false, false));
    assert_eq!(event(&mut wm, &mut watcher, b"DU"), (false, false, false));
    let state = screen.lock().unwrap();
    assert_eq!(state.supervision, Supervision::Watching);
    assert_eq!(state.generation, 1);
}

#[test]
fn refused_child_waits_for_presentation_then_releases_delay() {
    use super::REFUSED_GRACE;
    let screen = Mutex::new(Screen {
        supervision: Supervision::Watching,
        wanted: true,
        running: true,
        failures: 3,
        ..Screen::default()
    });
    // The compositor sends no status while a public client holds the lock.
    let mut state = screen.lock().unwrap();
    state.refused();
    assert!(!state.wanted && !state.running);
    assert_eq!(state.failures, 0);
    assert!(!state.release_delay(true), "locked frame not yet confirmed");
    state.refused_at = Some(stilra_sys::time::instant() - REFUSED_GRACE);
    assert!(state.release_delay(true), "bounded wait elapsed");
    assert!(!state.release_delay(false));
    state.refused_at = Some(stilra_sys::time::instant());
    state.drawn = true;
    assert!(state.release_delay(true), "presentation confirmed");
}

#[test]
fn no_second_lock_after_refusal_and_unlock() {
    let mut screen = Screen {
        supervision: Supervision::Watching,
        wanted: true,
        running: true,
        ..Screen::default()
    };
    screen.refused();
    // The other client unlocks: nothing is wanted, so the watcher stays idle.
    assert!(!(screen.wanted && !screen.running));
}

#[test]
fn standalone_child_owns_readiness_and_retries_until_clean_exit() {
    use super::Retry;
    let mut screen = Screen {
        running: true,
        wanted: true,
        ..Screen::default()
    };
    screen.child_drawn(0);
    assert!(screen.release_delay(true));
    assert!(matches!(screen.ended(false), Retry::After(_)));
    assert!(screen.wanted);
    assert!(!screen.release_delay(true));
    screen.running = true;
    assert_eq!(screen.ended(true), Retry::Stop);
    assert!(!screen.wanted);
}
