//! What the control socket of `wm-profile-glue` needs from above it: the settings bisect (it
//! reloads the config) and the report writers (`wm-profile-report`).
use super::{bisect::Bisect, dump, evidence, memory};
use crate::State;
use std::{
    io,
    path::{Path, PathBuf},
};
use stilra_sys::event::Poll;
use stilra_trace::profile;
use wm_profile_glue::control::Host;
use wm_profile_report::retention;

pub(crate) struct Reports(Bisect);

impl Host for Reports {
    const RETENTION: fn(&str) -> bool = retention::priority;

    fn new(poll: &Poll) -> io::Result<Self> {
        Bisect::new(poll).map(Self)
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
