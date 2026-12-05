use std::sync::Arc;

use files_ops::{devices::Drive, lanes::Priority, loader::Task};
use stilra_app::Runtime;
use stilra_dbus::{Connection, ServiceSource};
use stilra_sys::event::Poll;
use stilra_udisks::Outcome;

use super::{DeviceError, Request, rows};
use crate::app::{App, navigation::Direction, theme::DeviceRows};

const BUSY_TOKEN: u64 = u64::MAX - 1;

impl App {
    pub(in crate::app) fn register_devices(&mut self, runtime: &mut Runtime<'_, Self>) {
        if let Ok(poll) = Poll::new().map(Arc::new)
            && runtime
                .on_readable(poll.clone(), |app, _| {
                    app.devices_ready();
                    Ok(true)
                })
                .is_ok()
        {
            self.sidebar.devices.poll = Some(poll);
        }
    }

    pub(in crate::app) fn update_devices(&mut self) {
        let devices = &mut self.sidebar.devices;

        if let Some(poll) = devices.poll.take() {
            devices.link = Connection::system()
                .and_then(|bus| ServiceSource::connect(bus, poll, 0))
                .ok();
        }

        match devices.request.take() {
            Some(Request::Command(drive, action)) if !devices.busy_scan => {
                if let Some(link) = &mut devices.link {
                    match link.command(|client, bus| client.start(bus, &drive, action)) {
                        Ok(true) => {
                            devices.error = None;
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

    pub(in crate::app) fn mounted_devices(&mut self, drives: Vec<Drive>) {
        self.sidebar.devices.mounted = drives;
        self.refresh_devices();
    }

    pub(in crate::app) fn refresh_devices(&mut self) {
        let devices = &self.sidebar.devices;
        self.sidebar.drives = rows::merge(
            &devices.mounted,
            devices.link.as_ref().map(|link| link.model().disks()),
            self.settings.device_rows == DeviceRows::All,
            &self.settings.hidden_mounts,
        );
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

    fn devices_ready(&mut self) {
        let Some(link) = &mut self.sidebar.devices.link else {
            return;
        };

        let mut changed = false;
        let mut outcomes = Vec::new();
        let result = link.ready(
            |message| {
                if let Some(stilra_dbus::Value::String(interface)) = message.body.first()
                    && message.member.as_deref() == Some("PropertiesChanged")
                {
                    self.trace
                        .emit(format_args!("files-device-property {interface}"));
                }
            },
            |(updated, outcome)| {
                changed |= updated;
                outcomes.extend(outcome);
            },
        );

        if result.is_err() {
            self.device_disconnected();
            return;
        }

        if changed {
            self.refresh_devices();
        }

        for outcome in outcomes {
            self.device_outcome(outcome);
        }
    }

    fn device_disconnected(&mut self) {
        self.sidebar.devices.link = None;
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
                        BUSY_TOKEN,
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
