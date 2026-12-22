//! Session lock dispatch and first-commit acknowledgement.
use crate::{
    Runtime,
    wl::{Wake, monotonic_ns},
};

use std::ops::ControlFlow;

type Result<T> = std::io::Result<T>;

impl<'a, M: 'static> Runtime<'a, M> {
    /// Dispatch pending events before testing exit. Acknowledge the first
    /// submitted frame before starting services that rely on a visible lock.
    pub fn run_lock(
        mut self,
        model: &mut M,
        mut frame: impl FnMut(&mut M, u64) -> Result<ControlFlow<i32, (u64, bool)>>,
        drawn: impl FnOnce(&mut M, &mut Self) -> Result<()>,
    ) -> Result<i32> {
        let mut drawn = Some(drawn);

        loop {
            self.wait.dispatch_pending(model)?;

            let (deadline, painted) = match frame(model, monotonic_ns())? {
                ControlFlow::Break(status) => {
                    // Flush unlock before disconnecting. Refused clients may already be gone.
                    self.wait.roundtrip(model).ok();
                    return Ok(status);
                }
                ControlFlow::Continue(frame) => frame,
            };

            self.wait.set_deadline(Some(deadline))?;

            if painted && let Some(drawn) = drawn.take() {
                self.wait.roundtrip(model)?;
                println!("drawn");
                drawn(model, &mut self)?;
                // The round trip may have dispatched events that nothing announces again.
                continue;
            }

            match self.wait.wait(false)? {
                Wake::External(token) => {
                    if !self.dispatch_external(model, token)? {
                        return Ok(1);
                    }
                }
                Wake::Disconnected(_) => return Ok(1),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wl::{Source, wayland_client};
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };
    use wayland_client::{
        Connection, Dispatch, QueueHandle,
        protocol::wl_callback::{self, WlCallback},
    };

    /// Set by an event, as the keyboard focus is.
    #[derive(Default)]
    struct Model {
        changed: bool,
    }

    impl Dispatch<WlCallback, ()> for Model {
        fn event(
            model: &mut Self,
            _: &WlCallback,
            _: wl_callback::Event,
            (): &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            model.changed = true;
        }
    }

    /// Answers two `wl_display.sync` requests in one packet, and hangs up on a third.
    fn answer(mut peer: UnixStream) {
        let mut requests = [0; 24];
        peer.read_exact(&mut requests).unwrap();
        let done = |request: usize| {
            let id = requests[request * 12 + 8..].first_chunk::<4>().unwrap();
            [u32::from_ne_bytes(*id), 12 << 16, 0].map(u32::to_ne_bytes)
        };
        let answers = [done(0), done(1)].concat();
        peer.write_all(answers.as_flattened()).unwrap();
        peer.read_exact(&mut requests[..12]).unwrap();
    }

    #[test]
    fn a_change_that_arrives_with_the_first_frame_s_answer_is_drawn_at_once() {
        let (peer, socket) = UnixStream::pair().unwrap();
        let connection = Connection::from_socket(socket).unwrap();
        let queue = connection.new_event_queue::<Model>();
        connection.display().sync(&queue.handle(), ());
        let server = std::thread::spawn(move || answer(peer));

        let runtime = Runtime::new(Source::from_queue(connection, queue)).unwrap();
        let mut first = None;
        let status = runtime.run_lock(
            &mut Model::default(),
            |model, now| {
                let deadline = *first.get_or_insert(now + 200_000_000);
                Ok(if model.changed {
                    ControlFlow::Break(i32::from(now >= deadline))
                } else {
                    ControlFlow::Continue((deadline, true))
                })
            },
            |_, _| Ok(()),
        );

        assert_eq!(status.unwrap(), 0, "it waited for the next deadline");
        server.join().unwrap();
    }
}
