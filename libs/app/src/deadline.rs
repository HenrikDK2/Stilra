use crate::{Action, App, Service};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    time::Duration,
};

use stilra_sys::event::Timer;

struct Deadline<F> {
    timer: Timer,
    callback: Option<F>,
    delay: Duration,
}

impl<F> AsFd for Deadline<F> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}

impl<M, F: FnOnce(&mut M) -> Action> Service<M> for Deadline<F> {
    fn start(&mut self, _: &mut M) -> io::Result<()> {
        let ns = u64::try_from(self.delay.as_nanos()).unwrap_or(u64::MAX);
        self.timer.set(ns.max(1))
    }

    fn ready(&mut self, model: &mut M) -> io::Result<Action> {
        self.timer.consume()?;
        Ok(self
            .callback
            .take()
            .map_or(Action::Keep, |callback| callback(model)))
    }
}

impl<'a, S> App<'a, S> {
    /// Run one callback after startup on the shared readiness loop.
    pub fn after<M>(
        self,
        delay: Duration,
        callback: impl FnOnce(&mut M) -> Action,
    ) -> io::Result<App<'a, (S, impl Service<M>)>> {
        Ok(self.attach(Deadline {
            timer: Timer::new()?,
            delay,
            callback: Some(callback),
        }))
    }
}
