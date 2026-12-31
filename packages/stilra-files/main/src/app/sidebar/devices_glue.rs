use files_ops::{devices::Drive, lanes::Priority, loader::Task};
use files_sidebar::devices::{DeviceError, Request, rows};
use stilra_app::{Runtime, system_bus::ServiceEvent};
use stilra_udisks::Outcome;

use crate::app::{App, navigation::Direction, theme::DeviceRows};

impl App {
    pub(in crate::app) fn register_devices(&mut self, runtime: &Runtime<'static, Self>) {
        self.register_gvfs(runtime);

        if let Ok(link) = runtime.prepare_service() {
            link.on_event(Self::devices_ready);
            link.observe_messages(|app, message| {
                if let Some(stilra_dbus::Value::String(interface)) = message.body.first()
                    && message.member.as_deref() == Some("PropertiesChanged")
                {
                    app.trace
                        .emit(format_args!("files-device-property {interface}"));
                }
            });
            self.services.udisks = Some(link);
        }
    }

    pub(in crate::app) fn update_devices(&mut self) {
        if let Some(link) = &self.services.udisks
            && let Err(error) = link.start()
        {
            stilra_log::warn!("operation", "udisks service start failed: {error}");
        }

        let busy_scan = self.sidebar.devices.busy_scan;
        match self.sidebar.devices.request.take() {
            Some(Request::Command(drive, action)) if !busy_scan => {
                if let Some(link) = &self.services.udisks
                    && link.state(|_| ()).is_some()
                {
                    match link.command(|client, bus| client.start(bus, &drive, action)) {
                        Ok(true) => {
                            self.sidebar.devices.error = None;
                            self.damage.add(self.layout.sidebar);
                        }
                        Ok(false) => {}
                        Err(_) => self.device_disconnected(),
                    }
                }
            }
            Some(Request::Terminal(path)) => self.terminal(path),
            _ => {}
        }
    }

    pub(in crate::app) fn mounted_devices(
        &mut self,
        drives: Vec<Drive>,
        local: Vec<files_ops::devices::LocalShare>,
    ) {
        let destination = self.sidebar_destination();
        // Grid emblems follow the share list.
        if local != self.sidebar.local_shares {
            self.invalidate();
            self.trace
                .emit(format_args!("files-local-shares n={}", local.len()));
        }
        self.sidebar.local_shares = local;
        self.sidebar.devices.mounted = drives;
        self.rebuild_devices(destination);
    }

    pub(in crate::app) fn refresh_devices(&mut self) {
        self.rebuild_devices(self.sidebar_destination());
    }

    fn rebuild_devices(&mut self, destination: Option<files_sidebar::Destination>) {
        let merge = |disks: Option<&std::collections::BTreeMap<String, stilra_udisks::Disk>>| {
            rows::merge(
                &self.sidebar.devices.mounted,
                disks,
                self.settings.device_rows == DeviceRows::All,
                &self.settings.hidden_mounts,
            )
        };

        self.sidebar.drives = self
            .services
            .udisks
            .as_ref()
            .and_then(|link| link.state(|client| merge(Some(client.disks()))))
            .unwrap_or_else(|| merge(None));
        self.sidebar.refresh_saved_shares();
        self.restore_sidebar_destination(destination);
        self.sidebar.spaces.retain(|point, _| {
            self.sidebar
                .drives
                .iter()
                .any(|drive| drive.points.contains(point))
        });
        self.damage.add(self.layout.sidebar);
        self.damage.add(self.layout.footer);
        self.trace.emit(format_args!(
            "files-devices rows={} managed={}",
            self.sidebar.drives.len(),
            self.sidebar
                .drives
                .iter()
                .filter(|drive| drive.service.is_some())
                .count()
        ));
        self.queue_space();
    }

    fn devices_ready(&mut self, event: ServiceEvent<(bool, Option<Outcome>)>) {
        let devices = &mut self.sidebar.devices;

        match event {
            ServiceEvent::Message((changed, outcome)) => {
                devices.changed |= changed;
                devices.outcomes.extend(outcome);
            }
            ServiceEvent::BatchComplete => {
                let changed = std::mem::take(&mut devices.changed);
                let mut outcomes = std::mem::take(&mut devices.outcomes);

                if changed {
                    self.refresh_devices();
                }

                for outcome in outcomes.drain(..) {
                    self.device_outcome(outcome);
                }

                self.sidebar.devices.outcomes = outcomes;
            }
            ServiceEvent::Disconnected(_) => self.device_disconnected(),
            ServiceEvent::Reconnected => {}
        }
    }

    fn device_disconnected(&mut self) {
        self.sidebar.devices.error = None;
        self.report("Disk service disconnected".into());
        self.refresh_devices();
    }

    fn device_outcome(&mut self, outcome: Outcome) {
        match outcome.result {
            Ok(Some(path)) => self.navigate(path, Direction::Visit),
            Ok(None) => self.trace.emit(format_args!(
                "files-device-complete drive={}",
                outcome.drive
            )),
            Err(error) => {
                stilra_log::warn!("operation", "Drive {}: {}", outcome.drive, error.message);
                let terminal = error.busy.then(|| error.mounts.first().cloned()).flatten();

                let text = if error.busy {
                    "Device is busy".into()
                } else {
                    error.message
                };
                self.sidebar.devices.error = Some(DeviceError {
                    drive: outcome.drive,
                    text,
                    terminal,
                });

                if error.busy && !error.mounts.is_empty() {
                    self.sidebar.devices.busy_scan = self.lanes.load(
                        crate::app::next_token(),
                        None,
                        Priority::Visible,
                        Task::BusyDevice(error.mounts),
                    );
                }

                self.damage.add(self.layout.sidebar);
            }
        }
    }

    pub(in crate::app) fn device_busy(&mut self, process: Option<String>) {
        self.sidebar.devices.busy_scan = false;

        if let Some(error) = &mut self.sidebar.devices.error {
            if let Some(process) = process {
                error.text = format!("Busy: {process}");
            }

            self.trace
                .emit(format_args!("files-device-error {}", error.text));
            self.damage.add(self.layout.sidebar);
        }
    }
}
