//! The fixture as the journey harness's [`Compositor`]: in process for wm's own journeys,
//! and behind the `journey-wm` host's socket for the apps' journeys.

use super::{Codes, Compositor, Fixture, LayerInfo, Options};
use std::os::{fd::BorrowedFd, unix::net::UnixStream};
use stilra_wm_control::{LockRecovery, Sample};

impl Compositor for Fixture {
    fn boot(options: Options) -> Self {
        Self::with_options(options)
    }

    fn layers(&self) -> Vec<LayerInfo> {
        Self::layers(self)
    }

    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn wakeups(&self) -> BorrowedFd<'_> {
        Self::wakeups(self)
    }

    fn connect_external(&mut self) -> UnixStream {
        Self::connect_external(self)
    }

    fn connect_portal(&mut self) -> UnixStream {
        Self::connect_portal(self)
    }

    fn signals_hdr(&self) -> bool {
        Self::signals_hdr(self)
    }

    fn codes(&mut self) -> Codes {
        Self::codes(self)
    }

    fn ctl(&mut self, line: &str) -> Result<String, String> {
        Self::ctl(self, line)
    }

    fn reload_config(&mut self) -> Vec<String> {
        Self::reload_config(self)
    }

    fn set_lock_recovery(&mut self, recovery: LockRecovery) {
        Self::set_lock_recovery(self, recovery.command());
    }

    fn start_profile(&self) {
        super::external::start_profile();
    }

    fn stop_profile(&mut self) -> Vec<Sample> {
        super::external::stop_profile()
            .samples()
            .iter()
            .map(|sample| Sample {
                name: sample.name.to_owned(),
                args: sample.args,
            })
            .collect()
    }
}
