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
                // The roundtrip may have delivered keyboard focus or the end of the lock,
                // which would otherwise wait for the next wakeup.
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
