use stilra_wlclient::{activation::Activation, monotonic_ns};

use super::Overlay;

// Bound teardown if the compositor cannot answer the activation request.
const TOKEN_TIMEOUT_NS: u64 = 100_000_000;

impl Overlay {
    pub(super) fn request_activation(&mut self, app_id: &str) -> Option<u64> {
        self.activation.as_ref()?.request(
            self.seat.wl_seat()?,
            self.seat.serial(),
            Some(self.view.as_ref()?.surface()),
            app_id,
            |window, token| window.activation_reply = Some(token.to_owned()),
        );
        Some(monotonic_ns() + TOKEN_TIMEOUT_NS)
    }
}

pub(super) type Protocol = Activation<Overlay>;

stilra_wlclient::delegate_activation!(Overlay);

#[test]
fn pending_activation_does_not_spin_on_unread_worker() {
    use std::{
        io::Write,
        os::{fd::AsFd, unix::net::UnixStream},
    };
    let poll = stilra_sys::event::Poll::new().unwrap();
    let (reader, mut writer) = UnixStream::pair().unwrap();
    poll.watch(reader.as_fd(), 0).unwrap();
    writer.write_all(&[1]).unwrap();
    assert_eq!(poll.try_wait().unwrap(), Some(0));
    stop_workers(&poll, &[reader.as_fd()]).unwrap();
    assert_eq!(poll.try_wait().unwrap(), None);
}

// Worker descriptors are borrowed and only the model knows how to drain
// them. Once activation starts the model will never update again.
pub(super) fn stop_workers(
    poll: &stilra_sys::event::Poll,
    workers: &[std::os::fd::BorrowedFd<'_>],
) -> std::io::Result<()> {
    for &worker in workers {
        poll.unwatch(worker)?;
    }
    Ok(())
}
