use std::{io, process::Child};
use stilra_sys::peercred::PeerProcess;

#[test]
fn final_sound_can_be_reaped_without_another_delivery() {
    use std::{os::fd::AsFd, process::Command, time::Duration};
    let mut player = Player::new(Command::new("true").spawn().unwrap()).unwrap();
    let pid = player.child.id();
    assert!(stilra_sys::event::wait_readable(player.exit.as_fd(), Duration::from_secs(2)).unwrap());
    assert!(player.finished().unwrap());
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}

#[test]
fn stopping_during_playback_kills_and_reaps_the_player() {
    let mut player = Player::new(
        std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap(),
    )
    .unwrap();
    let pid = player.child.id();
    assert!(!player.finished().unwrap());
    drop(player);
    assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
}

pub(super) struct Player {
    child: Child,
    pub(super) exit: PeerProcess,
}

impl Player {
    pub(super) fn new(mut child: Child) -> io::Result<Self> {
        match PeerProcess::from_pid(child.id()) {
            Ok(exit) => Ok(Self { child, exit }),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }
    pub(super) fn finished(&mut self) -> io::Result<bool> {
        self.child.try_wait().map(|status| status.is_some())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Child remembers a collected status, so this cannot signal a reused PID.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
