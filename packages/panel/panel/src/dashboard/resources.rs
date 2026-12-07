use crate::{Result, State, drawer::View};
use std::{path::PathBuf, sync::mpsc::Sender};
use stilra_app::Runtime;
use stilra_os::usage::{Sample, Usage};

const REFRESH_NS: u64 = 1_000_000_000;
const CPU_BASELINE_NS: u64 = 250_000_000;

#[derive(Default)]
pub(crate) struct Resources {
    pub(crate) usage: Usage,
    sample: Option<Sample>,
    monotonic_deadline_ns: Option<u64>,
    pending: bool,
}

impl Resources {
    pub(crate) fn watch(runtime: &mut Runtime<'_, State>) -> Result<Sender<()>> {
        let proc = std::env::var_os("WM_TEST_PANEL_PROC")
            .map_or_else(|| PathBuf::from("/proc"), PathBuf::from);

        stilra_app::worker(
            runtime,
            "panel-resources",
            move |()| Sample::read(&proc),
            |state, sample| {
                state.resources.complete(sample);
                Ok(())
            },
        )
    }

    fn complete(&mut self, sample: Sample) {
        self.pending = false;

        if self.monotonic_deadline_ns.is_none() {
            return;
        }

        let mut usage = sample.since(self.sample);

        if self
            .sample
            .is_some_and(|previous| sample.same_cpu(previous))
        {
            usage.cpu = self.usage.cpu;
        }

        self.usage = usage;
        self.sample = Some(sample);
    }
}

impl State {
    pub(crate) fn refresh_resources(
        &mut self,
        monotonic_now_ns: u64,
        job: &Sender<()>,
    ) -> Result<Option<u64>> {
        let resources = &mut self.resources;
        let visible = self
            .screens
            .iter()
            .any(|(_, screen)| screen.drawer == Some(View::Dashboard));

        if !visible {
            resources.monotonic_deadline_ns = None;
            resources.sample = None;
            resources.usage = Usage::default();
            return Ok(None);
        }

        if resources.pending {
            return Ok(None);
        }

        if let Some(monotonic_deadline_ns) = resources
            .monotonic_deadline_ns
            .filter(|&monotonic_deadline_ns| monotonic_deadline_ns > monotonic_now_ns)
        {
            return Ok(Some(monotonic_deadline_ns));
        }

        let interval = if resources.sample.is_some() {
            REFRESH_NS
        } else {
            CPU_BASELINE_NS
        };
        let delay_ns = interval / u64::from(stilra_os::time::scale());
        resources.monotonic_deadline_ns = Some(monotonic_now_ns.saturating_add(delay_ns));
        job.send(())?;
        resources.pending = true;

        Ok(None)
    }
}
