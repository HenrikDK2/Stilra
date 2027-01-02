//! The report writers behind the control socket of `wm-profile-glue`.
use super::{dump, evidence, memory};
use crate::retention;
use std::{
    io,
    path::{Path, PathBuf},
};
use stilra_sys::event::Poll;
use stilra_trace::profile;
use wm_profile_glue::control::Host;
use wm_state::State;

/// The settings bisect of the composition root: it reloads the config, which nothing here can.
pub trait Bisection: Sized {
    fn new(poll: &Poll) -> io::Result<Self>;
    fn apply(
        &mut self,
        case: &str,
        config: Option<&Path>,
        state: &mut State,
    ) -> io::Result<&'static str>;
    fn restore(&mut self, state: &mut State) -> io::Result<()>;
    fn expire(&mut self, state: &mut State) -> io::Result<()>;
}

/// The control socket's host: the caller's bisect and this crate's report writers.
pub struct Reports<B>(B);

impl<B: Bisection> Host for Reports<B> {
    const RETENTION: fn(&str) -> bool = retention::priority;

    fn new(poll: &Poll) -> io::Result<Self> {
        B::new(poll).map(Self)
    }

    fn bisect(
        &mut self,
        case: &str,
        config: Option<&Path>,
        state: &mut State,
    ) -> io::Result<&'static str> {
        self.0.apply(case, config, state)
    }

    fn restore(&mut self, state: &mut State) -> io::Result<()> {
        self.0.restore(state)
    }

    fn expire(&mut self, state: &mut State) -> io::Result<()> {
        self.0.expire(state)
    }

    fn start_recording() {
        evidence::start_recording();
    }

    fn stop_recording() {
        evidence::stop_recording();
    }

    fn sample_memory(state: &State) {
        memory::sample(state);
    }

    fn memory_stats(command: &str, state: &State, replier: profile::Replier) -> io::Result<()> {
        memory::start_stats(command, state, replier)
    }

    fn dump(command: &str, state: &State, replier: profile::Replier) -> io::Result<PathBuf> {
        dump::start_dump(command, state, replier)
    }
}
