//! `output` on the running compositor.

use super::live::Live;
use crate::output::settings::change_output;
use std::path::{Path, PathBuf};
use wm_core::config::NamedOutput;
use wm_ctl::output::{MonitorStatus, Monitors, Shown};
use wm_output::outputs::Output;

impl Live<'_, '_> {
    /// `monitor` is the index of a connected output; `None` for one that is off.
    fn monitor_status(&self, output: &Output, monitor: Option<usize>) -> MonitorStatus {
        let settings = &self.state.displays.monitors;
        let primary = settings.primary(&self.state.outputs);
        let shown = monitor.map(|monitor| Shown {
            size: output.native_size(),
            refresh_mhz: output.refresh_mhz,
            scale: output.scale.label(),
            position: output.position,
            number: self.state.model.monitor_number(monitor).unwrap_or(0),
            workspace: self.state.model.workspace_on(monitor).map_or(0, |w| w + 1),
            primary: monitor == primary,
        });

        MonitorStatus {
            id: output.id,
            name: output.name.clone(),
            description: output.description.clone(),
            shown,
            block: settings.block_of(output).to_owned(),
        }
    }
}

impl Monitors for Live<'_, '_> {
    fn monitors(&self) -> Vec<MonitorStatus> {
        let mut all: Vec<_> = (0..)
            .zip(&self.state.outputs)
            .map(|(index, output)| self.monitor_status(output, Some(index)))
            .collect();
        all.sort_unstable_by_key(|status| status.shown.as_ref().map(|shown| shown.number));
        let off = self.state.displays.unplugged.iter();
        all.extend(
            off.filter(|output| output.connected)
                .map(|output| self.monitor_status(output, None)),
        );

        all
    }

    fn change_monitor(&mut self, id: u32, change: NamedOutput) -> Result<(), String> {
        self.refuse_blind()?;
        let session = self.kms.as_ref().and_then(|parts| parts.session.as_ref());

        if let (Some(mode), Some(session)) = (change.mode, session) {
            session
                .offers(id, mode)
                .map_err(|error| error.to_string())?;
        }

        change_output(self.state, id, change);

        Ok(())
    }

    fn primary_blocks(&self) -> Vec<String> {
        self.state.displays.monitors.primary_blocks()
    }

    fn settings_path(&self) -> Option<PathBuf> {
        self.config.map(Path::to_path_buf)
    }
}
