//! SDR white from the monitor's own brightness setting (DDC/CI).
//!
//! The read starts when the connector is planned and answers whenever the monitor does
//! (`stilra_sys::ddc::request` returns `Pending` first). When it arrives and neither the
//! config nor a stored state chose a white, the white eases to the modelled value over
//! 300 ms and the value is stored once, with a note saying where it came from; later
//! sessions read the state and never wait for the monitor. No reply: the next tier stays,
//! logged once.
use crate::{backend::kms::plan::hdr::HdrPlan, state::State, trace::Event};
use std::path::PathBuf;
use stilra_display::{MonitorId, Range};
use stilra_sys::ddc::{Brightness, Reading};

/// Time the white takes to move to the DDC value.
const EASE_NS: u64 = 300_000_000;
/// Fixture reply delay: the fake read is `Pending` first like the real one.
const FIXTURE_DELAY_NS: u64 = 150_000_000;

pub(super) struct Watch {
    connector: String,
    /// Headless/nested: the reply comes from `fixture.ddc`, not an I2C bus.
    fixture: bool,
    started_ns: u64,
}

pub(super) struct Ease {
    pub(super) from: f64,
    pub(super) to: f64,
    pub(super) start_ns: u64,
    /// Whole nits last handed to the renderer; `None` before the first step.
    pub(super) shown: Option<u16>,
    /// A panel brightness request drives this ease: its percentage is stored at the end.
    pub(super) brightness: Option<u8>,
}

#[derive(Default)]
pub(crate) struct DdcWhite {
    pub(super) watch: Option<Watch>,
    pub(super) ease: Option<Ease>,
    /// White to put into MaxFALL once the ease ended.
    pub(super) signal: Option<u16>,
}

/// Plan time: the white the InfoFrame carries is the stored one, else the DDC one when its
/// reply is already in. Starts the read.
pub(crate) fn plan_white(hdr: &mut HdrPlan, connector: &str) {
    let id = MonitorId::new(Some(&hdr.identity), connector);
    let state = super::super::ctl::persist::load(&id).white.map(f64::from);

    let ddc = match stilra_sys::ddc::request(connector) {
        Reading::Done(Ok(b)) => Some(hdr.range.white(b.value, b.max)),
        _ => None,
    };

    hdr.known_white(state, ddc);
}

/// True the first time per process that `connector` is reported unavailable.
fn first_report(connector: &str) -> bool {
    static REPORTED: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();

    REPORTED
        .get_or_init(Default::default)
        .lock()
        .is_ok_and(|mut reported| reported.insert(connector.to_owned()))
}

/// `value max` of `fixture.ddc`, or `timeout`; absent: no DDC on the fixture.
fn fixture_reply() -> Option<Result<Brightness, String>> {
    let path = std::env::var_os("XDG_CONFIG_HOME")
        .map(|home| PathBuf::from(home).join("stilra/fixture.ddc"))?;
    let text = std::fs::read_to_string(path).ok()?;
    let mut numbers = text.split_whitespace().map(str::parse::<u16>);

    Some(match (numbers.next(), numbers.next()) {
        (Some(Ok(value)), Some(Ok(max))) if max > 0 => Ok(Brightness { value, max }),
        _ => Err("timeout".to_owned()),
    })
}

impl State {
    /// Starts watching the DDC read of `connector` (the fixture reply when `fixture`).
    pub(crate) fn watch_ddc_white(&mut self, connector: &str, fixture: bool) {
        if self
            .color_control
            .base()
            .is_none_or(|s| s.monitor.id.is_none())
        {
            return;
        }

        if fixture && fixture_reply().is_none() {
            return;
        }

        if !fixture {
            let _ = stilra_sys::ddc::request(connector);
        }

        self.color_control.ddc.watch = Some(Watch {
            connector: connector.to_owned(),
            fixture,
            started_ns: stilra_sys::time::monotonic_ns(),
        });
    }

    /// After a config reload of a headless/nested fixture monitor: read its fake reply once.
    pub(crate) fn watch_ddc_fixture(&mut self) {
        let fresh = self
            .color_control
            .base()
            .is_some_and(|s| s.monitor.ddc_note.is_none() && s.monitor.ddc_white.is_none());
        let name = self.outputs.first().map(|output| output.name.clone());

        if let Some(name) =
            name.filter(|_| fresh && self.output_color.is_some() && !self.ddc_white_active())
        {
            self.watch_ddc_white(&name, true);
        }
    }

    /// A DDC read or a white ease needs the frame clock.
    pub(crate) fn ddc_white_active(&self) -> bool {
        self.color_control.ddc.watch.is_some() || self.color_control.ddc.ease.is_some()
    }

    /// MaxFALL white to commit once, after the ease ended.
    pub(crate) fn take_max_fall_signal(&mut self) -> Option<u16> {
        self.color_control.ddc.signal.take()
    }

    /// Per frame at the frame time `now`: poll the reply, then run the ease.
    pub(crate) fn advance_ddc_white(&mut self, now: u64) {
        if self.color_control.ddc.ease.is_some() {
            self.step_white_ease(now);

            return;
        }

        let Some(watch) = &self.color_control.ddc.watch else {
            return;
        };

        let reading = if watch.fixture {
            match fixture_reply() {
                Some(reply) if now.saturating_sub(watch.started_ns) >= FIXTURE_DELAY_NS => {
                    Reading::Done(reply)
                }
                _ => Reading::Pending,
            }
        } else {
            stilra_sys::ddc::request(&watch.connector)
        };

        if let Reading::Done(result) = reading {
            let connector = watch.connector.clone();

            self.color_control.ddc.watch = None;
            self.apply_ddc(connector, result, now);
        }
    }

    fn apply_ddc(&mut self, connector: String, result: Result<Brightness, String>, now: u64) {
        let Some(base) = self.color_control.base_mut() else {
            return;
        };

        let reading = match result {
            Ok(reading) => reading,
            Err(reason) => {
                base.monitor.ddc_note = Some(format!("unavailable ({reason})"));

                if first_report(&connector) {
                    stilra_log::warn!(
                        "hdr",
                        "DDC brightness unavailable ({reason}); using the next white source"
                    );
                }

                return;
            }
        };

        let range = base
            .monitor
            .range
            .unwrap_or_else(|| Range::fallback(base.frame_average));
        let target = range.white(reading.value, reading.max);
        let note = format!(
            "ddc {}/{}, {} -> {target:.0} nits",
            reading.value,
            reading.max,
            range.describe()
        );
        let first = base.white.is_none()
            && base.monitor.state.white.is_none()
            && base.monitor.ddc_white.is_none();
        let before = f64::from(base.resolved_white().0);
        let id = base.monitor.id.clone();

        base.monitor.ddc_white = Some(target);
        base.monitor.ddc_note = Some(note.clone());
        stilra_log::info!("hdr", "SDR white from the monitor: {note}");

        if !first {
            return;
        }

        if let Some(id) = id {
            let white = target.round().clamp(1., f64::from(u16::MAX)) as u16;
            let source = format!("white {white} from {note}");

            if let Err(error) = super::super::ctl::persist::update(&id, |state| {
                state.white = Some(white);
                state.notes.push(source);
            }) {
                stilra_log::warn!("monitor", "cannot store the DDC white: {error}");
            }
        }

        self.color_control.ddc.ease = Some(Ease {
            from: before,
            to: target,
            start_ns: now,
            shown: None,
            brightness: None,
        });
    }

    fn step_white_ease(&mut self, now: u64) {
        let Some(ease) = &mut self.color_control.ddc.ease else {
            return;
        };

        let progress = (now.saturating_sub(ease.start_ns) as f64 / EASE_NS as f64).min(1.);
        let nits = ease.from + (ease.to - ease.from) * progress;
        let step = nits.round().clamp(1., f64::from(u16::MAX)) as u16;
        let (shown, from, to, start_ns) = (ease.shown, ease.from, ease.to, ease.start_ns);
        let brightness = ease.brightness;

        // A runtime `hdr white` during the ease wins.
        if shown.is_some() && self.color_control.white() != shown {
            self.color_control.ddc.ease = None;

            return;
        }

        if progress >= 1. {
            self.color_control.ddc.ease = None;

            if let Some(percent) = brightness {
                self.settle_brightness(percent, step);

                return;
            }

            self.color_control.white = None;
            self.retune();
            self.color_control.ddc.signal = Some(step);
            self.trace.push(Event::Number("ddc-white", u64::from(step)));
            stilra_log::info!(
                "hdr",
                "SDR white eased {from:.0} -> {to:.0} nits in {} ms",
                now.saturating_sub(start_ns) / 1_000_000
            );

            return;
        }

        if shown != Some(step) {
            if let Some(ease) = &mut self.color_control.ddc.ease {
                ease.shown = Some(step);
            }

            self.color_control.white = Some(step);
            self.retune();
        }
    }
}
