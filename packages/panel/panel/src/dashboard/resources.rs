use crate::{Result, State, drawer::View, paint::RAIL_WIDTH};
use std::{path::PathBuf, sync::mpsc::Sender};
use stilra_app::Runtime;
use stilra_os::usage::{Sample, Usage};

const REFRESH_NS: u64 = 1_000_000_000;
// Let aggregate /proc/stat counters advance over several USER_HZ ticks before
// taking the second sample for the first visible reading.
const CPU_BASELINE_NS: u64 = 50_000_000;

#[derive(Default)]
pub(crate) struct Resources {
    pub(crate) usage: Usage,
    sample: Option<Observation>,
    deadline: Option<u64>,
    completed: Option<Observation>,
    reading: Reading,
    approaching: bool,
    prime: bool,
    visible: bool,
}

#[derive(Clone, Copy)]
struct Observation {
    sample: Sample,
    at: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Reading {
    #[default]
    Idle,
    Pending,
    Cancelled,
}

impl Resources {
    pub(crate) fn watch(runtime: &mut Runtime<'_, State>) -> Result<Sender<()>> {
        let proc = std::env::var_os("WM_TEST_PANEL_PROC")
            .map_or_else(|| PathBuf::from("/proc"), PathBuf::from);

        stilra_app::worker(
            runtime,
            "panel-resources",
            move |()| Observation {
                sample: Sample::read(&proc),
                at: stilra_wlclient::monotonic_ns(),
            },
            |state, sample| {
                state.resources.completed = Some(sample);
                Ok(())
            },
        )
    }

    fn complete(&mut self, observation: Observation, time_scale: u64) {
        if std::mem::take(&mut self.reading) == Reading::Cancelled {
            return;
        }

        let previous = self.sample.replace(observation);

        if !self.visible {
            return;
        }

        let mut usage = observation
            .sample
            .since(previous.map(|previous| previous.sample));

        if previous.is_some_and(|previous| observation.sample.same_cpu(previous.sample)) {
            usage.cpu = self.usage.cpu;
        }

        self.usage = usage;

        let interval = if previous.is_some() {
            REFRESH_NS
        } else {
            CPU_BASELINE_NS
        };
        let deadline = observation.at.saturating_add(interval / time_scale);
        self.deadline = Some(deadline);
    }

    fn schedule(
        &mut self,
        visible: bool,
        approaching: bool,
        now: u64,
        job: &Sender<()>,
    ) -> Result<Option<u64>> {
        self.prime |= approaching && !self.approaching && !visible;
        self.approaching = approaching;
        let opening = visible && !self.visible;
        self.visible = visible;
        let time_scale = u64::from(stilra_os::time::scale());

        if !visible {
            self.deadline = None;
            self.usage = Usage::default();

            if !approaching {
                self.prime = false;
                self.sample = None;

                if self.reading == Reading::Pending {
                    self.reading = Reading::Cancelled;
                }
            }
        } else if opening {
            self.prime = false;
            self.sample = self
                .sample
                .filter(|sample| now.saturating_sub(sample.at) <= REFRESH_NS);

            if let Some(sample) = self.sample {
                self.deadline = Some(sample.at.saturating_add(CPU_BASELINE_NS / time_scale));
            }
        }

        if let Some(observation) = self.completed.take() {
            self.complete(observation, time_scale);
        }

        if self.reading != Reading::Idle {
            return Ok(None);
        }

        if let Some(deadline) = self.deadline.filter(|&deadline| deadline > now) {
            return Ok(Some(deadline));
        }

        if visible || std::mem::take(&mut self.prime) {
            job.send(())?;
            self.reading = Reading::Pending;
        }

        Ok(None)
    }
}

impl State {
    pub(crate) fn refresh_resources(
        &mut self,
        monotonic_now_ns: u64,
        job: &Sender<()>,
    ) -> Result<Option<u64>> {
        let pointer = self.seat.pointer_focus();
        let (x, y) = self.seat.position();
        let mut visible = false;
        let mut approaching = false;

        for (output, screen) in self.screens.iter() {
            visible |= screen.drawer == Some(View::Dashboard);

            if let Some(rail) = &screen.rail {
                let under_pointer = pointer.is_some_and(|key| key.output == output && !key.popup)
                    && (0.0..f64::from(RAIL_WIDTH)).contains(&x)
                    && (f64::from(rail.tray_top)..f64::from(rail.indicator_line.y)).contains(&y);
                let under_focus = rail.focus.current().is_some_and(|index| {
                    let widget = &rail.widgets[index];
                    widget.rect.y >= rail.tray_top && widget.rect.y < rail.indicator_line.y
                });
                approaching |= under_pointer || under_focus;
            }
        }

        self.resources
            .schedule(visible, approaching, monotonic_now_ns, job)
    }
}
