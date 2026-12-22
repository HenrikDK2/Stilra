use crate::{Result, State, dashboard::drawer::View, render::paint::RAIL_WIDTH};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use stilra_app::Runtime;
use stilra_os::usage::{Sample, Sampler, Usage};
use stilra_wlclient::monotonic_ns;

const REFRESH_NS: u64 = 1_000_000_000;
// Let aggregate /proc/stat counters advance over several USER_HZ ticks before
// taking the second sample for the first visible reading.
const CPU_BASELINE_NS: u64 = 50_000_000;

#[derive(Default)]
pub(crate) struct Resources {
    pub(crate) usage: Usage,
    view: ViewState,
}

#[derive(Clone, Copy)]
struct Observation {
    sample: Sample,
    at: u64,
}

#[derive(Default)]
struct ViewState {
    visible: bool,
    approaching: bool,
    generation: u64,
}

pub(crate) enum Activity {
    Parked,
    Tray { prime: bool },
    Dashboard { generation: u64 },
}

impl Resources {
    pub(crate) fn watch(runtime: &mut Runtime<'_, State>) -> Result<Sender<Activity>> {
        let (changes, inbox) = mpsc::channel();
        let mailbox = runtime.model_mailbox(|state, (generation, usage)| {
            let resources = &mut state.resources;

            // A read already in flight can finish after the drawer closes or reopens.
            if resources.view.visible && resources.view.generation == generation {
                resources.usage = usage;
            }
        })?;
        let mut monitor = Monitor {
            fixture: stilra_sys::test_var!("WM_TEST_PANEL_PROC").map(PathBuf::from),
            time_scale: u64::from(stilra_os::time::scale()),
            ..Monitor::default()
        };

        thread::Builder::new()
            .name("panel-resources".into())
            .spawn(move || {
                while let Some(activity) = monitor.next_activity(&inbox, &mailbox) {
                    monitor.set_activity(activity);
                }
            })?;

        Ok(changes)
    }
}

#[derive(Default)]
struct Monitor {
    usage: Usage,
    previous: Option<Observation>,
    polling: Option<Polling>,
    sampler: Sampler,
    fixture: Option<PathBuf>,
    time_scale: u64,
}

#[derive(Clone, Copy)]
struct Polling {
    generation: u64,
    deadline: u64,
}

impl Monitor {
    fn next_activity(
        &mut self,
        inbox: &Receiver<Activity>,
        mailbox: &stilra_app::Mailbox<(u64, Usage)>,
    ) -> Option<Activity> {
        // Keep the refresh deadline off the Wayland event loop. Only a changed
        // display value needs to wake it.
        while let Some(polling) = self.polling {
            let delay = Duration::from_nanos(polling.deadline.saturating_sub(monotonic_ns()));

            match inbox.recv_timeout(delay) {
                Ok(activity) => return Some(activity),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {
                    let (deadline, changed) = self.measure();
                    self.polling = Some(Polling {
                        deadline,
                        ..polling
                    });

                    if let Some(usage) = changed {
                        mailbox.send((polling.generation, usage)).ok()?;
                    }
                }
            }
        }

        inbox.recv().ok()
    }

    fn observe(&mut self, baseline: bool) -> Observation {
        let sample = match &self.fixture {
            // Journeys replace fixture files atomically between observations.
            Some(path) => Sample::read(path),
            None if baseline => self.sampler.cpu_baseline(),
            None => self.sampler.read(),
        };

        Observation {
            sample,
            at: monotonic_ns(),
        }
    }

    fn measure(&mut self) -> (u64, Option<Usage>) {
        let observation = self.observe(false);
        let previous = self.previous.replace(observation);
        let sample = observation.sample;

        let mut usage = sample.since(previous.map(|previous| previous.sample));

        if previous.is_some_and(|previous| sample.same_cpu(previous.sample)) {
            usage.cpu = self.usage.cpu;
        }

        let interval = if previous.is_some() {
            REFRESH_NS
        } else {
            CPU_BASELINE_NS
        };
        let deadline = observation.at.saturating_add(interval / self.time_scale);
        let last = std::mem::replace(&mut self.usage, usage);

        (deadline, (last != usage).then_some(usage))
    }

    fn set_activity(&mut self, activity: Activity) {
        self.polling = None;
        self.usage = Usage::default();

        match activity {
            Activity::Dashboard { generation } => {
                let now = monotonic_ns();
                self.previous = self
                    .previous
                    .filter(|sample| now.saturating_sub(sample.at) <= REFRESH_NS);
                let deadline = self.previous.map_or(now, |sample| {
                    sample.at.saturating_add(CPU_BASELINE_NS / self.time_scale)
                });
                self.polling = Some(Polling {
                    generation,
                    deadline,
                });
            }
            Activity::Parked => {
                self.previous = None;
                self.sampler = Sampler::default();
            }
            Activity::Tray { prime: true } => self.previous = Some(self.observe(true)),
            Activity::Tray { prime: false } => {}
        }
    }
}

impl State {
    pub(crate) fn refresh_resources(&mut self, changes: &Sender<Activity>) -> Result<()> {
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

        let resources = &mut self.resources;
        let view = &mut resources.view;
        let visibility_changed = visible != view.visible;
        let approaching_changed = approaching != view.approaching;
        view.visible = visible;
        view.approaching = approaching;

        if visibility_changed {
            view.generation = view.generation.wrapping_add(1);
            resources.usage = Usage::default();
        }

        if visible && visibility_changed {
            changes
                .send(Activity::Dashboard {
                    generation: view.generation,
                })
                .map_err(std::io::Error::other)?;
        } else if !visible && (visibility_changed || approaching_changed) {
            let activity = if approaching {
                Activity::Tray {
                    prime: approaching_changed,
                }
            } else {
                Activity::Parked
            };
            changes.send(activity).map_err(std::io::Error::other)?;
        }

        Ok(())
    }
}
