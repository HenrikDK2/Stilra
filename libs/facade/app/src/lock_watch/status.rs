//! One-way notifications from the compositor on the managed watcher's stdin.
//! L reserves recovery for the compositor, D confirms a mapped lock surface,
//! U ends that lock. The watcher can never grant access to the desktop.
use super::{Result, Screen};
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
                    state.managed_lock = true;
                    state.wanted = false;
                    state.drawn = status == b'D';
                }
                b'U' => {
                    state.managed_lock = false;
                    state.drawn = false;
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
        supervised: true,
        wanted: true,
        ..Screen::default()
    });
    let event = |wm: &mut UnixStream, watcher: &mut UnixStream, phases: &[u8]| {
        wm.write_all(phases).unwrap();
        receive(watcher, &screen).unwrap();
        let state = screen.lock().unwrap();
        assert!(!state.release_delay(false));
        (state.managed_lock, state.wanted, state.release_delay(true))
    };
    assert_eq!(event(&mut wm, &mut watcher, b"L"), (true, false, false));
    assert_eq!(event(&mut wm, &mut watcher, b"D"), (true, false, true));
    assert_eq!(event(&mut wm, &mut watcher, b"L"), (true, false, false));
    assert_eq!(event(&mut wm, &mut watcher, b"DU"), (false, false, false));
    assert_eq!(screen.lock().unwrap().generation, 1);
}

#[test]
fn refused_child_during_sleep_keeps_retry_and_delay_until_own_frame() {
    use super::Retry;
    let (_wm, mut watcher) = UnixStream::pair().unwrap();
    watcher.set_nonblocking(true).unwrap();
    let screen = Mutex::new(Screen {
        supervised: true,
        wanted: true,
        running: true,
        ..Screen::default()
    });
    // The compositor sends no status while a public client holds the lock.
    receive(&mut watcher, &screen).unwrap();
    let mut state = screen.lock().unwrap();
    assert!(matches!(state.ended(false), Retry::After(_)));
    assert!(state.wanted);
    assert!(!state.release_delay(true));
    assert!(!state.release_delay(false));
    state.running = true;
    state.child_drawn(0);
    assert!(state.release_delay(true));
    assert!(!state.release_delay(false));
}
