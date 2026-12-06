use super::{COMPLETE, State};
use std::io::{ErrorKind, Result};
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;
use stilra_sys::vk::Canvas;

pub(crate) const STAGING_IDLE: u64 = COMPLETE + 3;
const RETAIN_NS: u64 = 100_000_000;

/// Keep large staging allocations through a burst without rearming on every frame.
#[derive(Default)]
pub(super) struct StagingIdle {
    timer: Option<Timer>,
    deadline: u64,
}

impl StagingIdle {
    pub(super) fn submitted(&mut self, poll: &Poll) -> Result<()> {
        let deadline = monotonic_ns() + RETAIN_NS;

        if self.deadline == 0 {
            let timer = match &self.timer {
                Some(timer) => timer,
                None => self.timer.insert(Timer::registered(poll, STAGING_IDLE)?),
            };

            timer.set_at(deadline)?;
        }

        self.deadline = deadline;

        Ok(())
    }

    fn expire(&mut self, canvas: &mut Canvas) -> Result<()> {
        let Some(timer) = &mut self.timer else {
            return Ok(());
        };

        match timer.consume() {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(error) => return Err(error),
        }

        let now = monotonic_ns();

        if now < self.deadline {
            return timer.set_at(self.deadline);
        }

        if !canvas.trim_idle_uploads()? {
            return timer.set(RETAIN_NS);
        }

        self.deadline = 0;

        Ok(())
    }
}

impl State {
    pub(super) fn gpu_staging_idle(&mut self, poll: &Poll) {
        if let Some(gpu) = &mut self.gpu
            && let Err(error) = gpu.staging.expire(&mut gpu.canvas)
            && let Some(gpu) = self.gpu.take()
        {
            self.gpu_lost(gpu, error, poll);
        }
    }
}
