use std::{io, os::fd::AsFd};

use crate::{
    Action,
    wl::{ClientWait, Error, Poll, Source, Wake},
};

/// One readiness source. Keep its file descriptor stable until the run ends.
/// Implementations consume readiness before returning a model action.
pub trait Service<M>: AsFd {
    fn start(&mut self, _model: &mut M) -> io::Result<()> {
        Ok(())
    }

    fn ready(&mut self, model: &mut M) -> io::Result<Action>;
}

#[doc(hidden)]
pub trait Services<M> {
    const COUNT: u64;
    fn start(&mut self, model: &mut M) -> io::Result<()>;
    fn watch(&self, poll: &Poll) -> io::Result<()>;
    fn ready(&mut self, token: u64, model: &mut M) -> io::Result<Action>;
}

impl<M> Services<M> for () {
    const COUNT: u64 = 0;

    fn start(&mut self, _: &mut M) -> io::Result<()> {
        Ok(())
    }

    fn watch(&self, _: &Poll) -> io::Result<()> {
        Ok(())
    }

    fn ready(&mut self, _: u64, _: &mut M) -> io::Result<Action> {
        Ok(Action::Keep)
    }
}

impl<M, S: Service<M>, Rest: Services<M>> Services<M> for (Rest, S) {
    const COUNT: u64 = Rest::COUNT + 1;

    fn start(&mut self, model: &mut M) -> io::Result<()> {
        self.0.start(model)?;
        self.1.start(model)
    }

    fn watch(&self, poll: &Poll) -> io::Result<()> {
        self.0.watch(poll)?;
        poll.watch(self.1.as_fd(), Rest::COUNT)
    }

    fn ready(&mut self, token: u64, model: &mut M) -> io::Result<Action> {
        if token == Rest::COUNT {
            self.1.ready(model)
        } else {
            self.0.ready(token, model)
        }
    }
}

#[doc(hidden)]
pub enum Events<D> {
    Wayland(Source<D>),
    Shared(ClientWait<D>),
}

impl<D: 'static> Events<D> {
    pub fn new<M, S: Services<M>>(source: Source<D>, services: &S) -> Result<Self, Error> {
        if S::COUNT == 0 {
            return Ok(Self::Wayland(source));
        }

        let poll = Poll::new()?;
        services.watch(&poll)?;

        Ok(Self::Shared(ClientWait::new(source, poll)?))
    }

    pub fn next(&mut self, driver: &mut D) -> Result<Option<u64>, Error> {
        match self {
            Self::Wayland(source) => {
                source.blocking_dispatch(driver)?;
                Ok(None)
            }
            Self::Shared(wait) => match wait.wait(false)? {
                Wake::External(token) => Ok(Some(token)),
                Wake::Disconnected(error) => Err(error),
                _ => {
                    wait.dispatch_pending(driver)?;
                    Ok(None)
                }
            },
        }
    }
}
