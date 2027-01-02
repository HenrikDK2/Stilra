//! What a session knows about its monitors between two looks at the connectors.

use std::io;
use std::os::fd::AsFd;
use stilra_sys::event::{Poll, Timer};
use stilra_sys::time::monotonic_ns;
use wm_kms_heads::heads::probe::Probe;
use wm_kms_heads::heads::settle::Settle;
use wm_kms_heads::rest;
use wm_kms_scanout::stop;
use wm_settings::config::NamedOutput;

pub mod gone;
pub mod lid;

/// Wakeup of the probe that ended.
const PROBE: u64 = (1 << 55) + 8;

/// Wakeup of the time to look at the connectors.
const LOOK: u64 = (1 << 55) + 9;

/// When to look for monitors.
pub struct Monitors<'a> {
    pub settle: Settle,
    /// Without it the kernel's own knowledge has to do.
    pub probe: Option<Probe>,
    pub timer: Timer,
    /// What the timer is set to.
    pub armed: Option<u64>,
    /// A monitor that dropped its line has until then to return, and one that failed gets
    /// another try.
    pub returns: Option<u64>,
    /// When a monitor last came on or was asked to.
    pub woke: Option<u64>,
    /// How often looking for new monitors failed lately.
    pub tries: rest::Pauses,
    /// Monitors that failed with their first pictures.
    pub rests: rest::Rests,
    /// Outputs of the desktop whose monitor was not lit in the last pass.
    pub unlit: Vec<u32>,
    /// The output of the last monitor, which is gone. The desktop hears when it is off.
    pub last_gone: Option<u32>,
    /// CRTCs to turn off.
    pub stops: stop::Stops,
    /// Monitors turned off, whose framebuffers the driver may still read until then.
    pub gone: Vec<(u64, gone::Gone<'a>)>,
    pub look: bool,
    /// More monitors wait until the last one runs.
    pub coming: bool,
    /// Something from before this session may still run, once the monitors are lit.
    pub strays: bool,
    pub lid: lid::Lid<'a>,
    /// Monitors that cannot light up and why, as the user was told.
    pub dark: Vec<(String, String)>,
    /// `WM_TEST_KMS_FAULTS`: steps with a new monitor that fail, each as
    /// often as it is named: `find,add,frame,frame`. `first` is the first picture of a
    /// display that came back.
    pub faults: String,
    /// The settings the lit monitors follow, from the first pass on.
    pub applied: Option<Vec<NamedOutput>>,
}

impl Monitors<'_> {
    /// Looks once at the start, for the monitors beside the first.
    pub fn new(poll: &Poll) -> io::Result<Self> {
        let probe = Probe::new()
            .and_then(|probe| poll.watch(probe.as_fd(), PROBE).map(|()| probe))
            .inspect_err(|error| stilra_log::warn!("kms", "monitor probe: {error}"));

        Ok(Self {
            settle: Settle::default(),
            probe: probe.ok(),
            timer: Timer::registered(poll, LOOK)?,
            armed: None,
            returns: None,
            woke: None,
            tries: Default::default(),
            rests: Default::default(),
            unlit: Vec::new(),
            last_gone: None,
            stops: Default::default(),
            gone: Vec::new(),
            look: true,
            coming: false,
            strays: false,
            lid: Default::default(),
            dark: Vec::new(),
            faults: stilra_sys::test_string!("WM_TEST_KMS_FAULTS").unwrap_or_default(),
            applied: None,
        })
    }

    /// The kernel announced a change.
    pub fn changed(&mut self) {
        self.settle.event(monotonic_ns());
    }

    pub fn look_now(&mut self) {
        self.look = true;
    }

    /// The session goes dark and looks by its own clock. What is plugged in from now on, or
    /// was announced and waits for its probe, still brings a look.
    pub fn forget_look(&mut self) {
        self.look = false;
        self.coming = false;
    }

    /// Whether `token` was a wakeup of this; the loop then runs `follow_monitors`.
    pub fn woke(&mut self, token: u64) -> io::Result<bool> {
        match token {
            PROBE => {
                if let Some(probe) = &mut self.probe
                    && probe.finished()?
                {
                    self.look = true;

                    // The next pass probes once more.
                    if probe.stale() {
                        self.settle.event(0);
                    }
                }
            }
            LOOK => {
                self.timer.expired()?;
                self.armed = None;
            }
            lid::TOKEN => self.look |= self.lid.moved(),
            _ => return Ok(false),
        }

        Ok(true)
    }

    /// Whether to look at the connectors now.
    pub fn take_look(&mut self, now: u64) -> bool {
        self.look |= self.returns.take_if(|returns| *returns <= now).is_some();

        for (until, gone) in &mut self.gone {
            // Freeing what a CRTC still shows would wait for the driver.
            if self.stops.waits_for(gone.crtc()) {
                *until = now.saturating_add(gone::LETTING_GO_NS);
            }
        }

        self.gone.retain(|(until, _)| *until > now);

        std::mem::take(&mut self.look)
    }

    pub fn check_fault(&mut self, step: &str) -> io::Result<()> {
        if !self.faults.contains(step) {
            return Ok(());
        }

        self.faults = self.faults.replacen(step, "", 1);
        Err(io::Error::other("asked for by the test"))
    }

    /// Looking for new monitors failed: the next try, ever later.
    pub fn try_later(&mut self, now: u64) {
        self.tries.failed(now);

        if let Some(at) = self.tries.until(now) {
            self.look_at(at);
        }
    }

    /// A look is due at `at` at the latest.
    pub fn look_at(&mut self, at: u64) {
        self.returns = Some(self.returns.map_or(at, |returns| returns.min(at)));
    }

    /// Wakes the loop for whatever comes next.
    pub fn arm(&mut self) -> io::Result<()> {
        let next = (self.settle.due().into_iter())
            .chain(self.returns)
            .chain(self.gone.iter().map(|(until, _)| *until))
            .chain(self.stops.next())
            .chain(self.look.then_some(1))
            .min();

        if next != self.armed {
            self.timer.set_at(next.map_or(0, |at| at.max(1)))?;
            self.armed = next;
        }

        Ok(())
    }
}
