//! Wait for a protocol condition across dispatches without resetting its deadline.
use std::time::{Duration, Instant};
use wayland_client::EventQueue;

pub(super) fn until<D: 'static>(
    queue: &mut EventQueue<D>,
    state: &mut D,
    description: &str,
    mut ready: impl FnMut(&D) -> Result<bool, String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        queue.dispatch_pending(state)?;
        queue.flush()?;
        if ready(state)? {
            return Ok(());
        }

        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }

        if let Some(reader) = queue.prepare_read() {
            if !stilra_sys::event::wait_readable(reader.connection_fd(), remaining)? {
                break;
            }

            reader.read()?;
        }
    }

    Err(format!("timed out waiting for {description}").into())
}

#[test]
fn disconnected_peer_cannot_satisfy_an_unfinished_condition() {
    let (client, peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = wayland_client::Connection::from_socket(client).unwrap();
    let mut queue = conn.new_event_queue::<()>();
    drop(peer);
    assert!(until(&mut queue, &mut (), "reply", |_| Ok(false)).is_err());
}
