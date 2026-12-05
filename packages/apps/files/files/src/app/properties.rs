use std::{io, path::PathBuf};

use files_ops::{lanes::Priority, loader::Task, properties::Properties};
use stilra_app::ui::widgets::MenuItem;
use stilra_sys::inotify::DirectoryEvent;

use super::{
    App,
    list::bytes,
    menu::{MenuKind, PopupMenu},
};

impl App {
    pub(super) fn properties_affected(&self, event: &DirectoryEvent<'_>) -> bool {
        event.overflow()
            || (event.watch == self.navigation.watch
                && self
                    .menu
                    .as_ref()
                    .and_then(|popup| popup.target.as_deref())
                    .is_some_and(|path| path.file_name() == event.name))
    }

    pub(super) fn watch_properties(
        &self,
        runtime: &mut stilra_app::Runtime<'_, Self>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(properties) = self.property_watch.clone() {
            runtime.on_readable(properties, |app, watch| {
                if watch.changed()? {
                    app.refresh_properties();
                }

                Ok(true)
            })?;
        }

        Ok(())
    }

    pub(super) fn show_device_properties(&mut self, path: PathBuf) {
        let Some(drive) = self
            .sidebar
            .drives
            .iter()
            .find(|drive| drive.points.contains(&path))
        else {
            return;
        };
        let mut popup = PopupMenu::new(self, MenuKind::Properties, self.input.position(), None);
        popup.properties.push(drive.name.clone());
        popup.properties.extend(
            drive
                .points
                .iter()
                .map(|point| format!("Mount  {}", point.display())),
        );
        self.menu = Some(popup);
    }

    pub(super) fn show_properties(&mut self, path: PathBuf) {
        self.menu = Some(PopupMenu::new(
            self,
            MenuKind::Properties,
            self.input.position(),
            Some(path),
        ));
        self.refresh_properties();
    }

    pub(super) fn refresh_properties(&mut self) {
        let Some(popup) = self
            .menu
            .as_mut()
            .filter(|popup| matches!(popup.kind, MenuKind::Properties))
        else {
            return;
        };
        let Some(path) = popup.target.clone() else {
            return;
        };

        self.lanes.cancel(popup.token);
        popup.token = PopupMenu::next_token();

        if !self.lanes.load(
            popup.token,
            self.mounts.device(&path),
            Priority::Visible,
            Task::Properties(path, self.property_watch.clone()),
        ) {
            popup.properties = vec!["Properties queue is full".to_owned()];
            popup.damage.add(popup.area);
        }
    }

    pub(super) fn properties_loaded(&mut self, token: u64, result: io::Result<Properties>) {
        let Some(popup) = self.menu.as_mut().filter(|popup| popup.token == token) else {
            return;
        };

        let mut rows = Vec::new();

        if let Some(path) = &popup.target {
            rows.push(format!("Path  {}", path.display()));
        }

        match result {
            Ok(properties) => {
                self.trace.emit(format_args!(
                    "files-properties bytes={} files={} folders={} mode={:o}",
                    properties.bytes,
                    properties.files,
                    properties.folders,
                    properties.mode & 0o777,
                ));
                rows.push(format!(
                    "Size  {}{}",
                    bytes(properties.bytes),
                    if properties.incomplete {
                        " (partial)"
                    } else {
                        ""
                    }
                ));
                rows.push(format!(
                    "Items  {} files · {} folders",
                    properties.files, properties.folders
                ));
                let time = self.zone.local_time(properties.modified);
                rows.push(format!(
                    "Modified  {:04}-{:02}-{:02} {:02}:{:02}",
                    time.date.year, time.date.month, time.date.day, time.hour, time.minute
                ));
                rows.push(format!("Permissions  {}", permissions(properties.mode)));
                rows.extend(properties.details);
                popup.property_lease = properties.lease;
            }
            Err(error) => rows.push(format!("Could not read properties: {error}")),
        }

        popup.properties = rows;
        popup.damage.add(popup.area);
    }
}

pub(super) fn items(rows: &[String]) -> Vec<MenuItem<'_>> {
    if rows.is_empty() {
        vec![MenuItem::Label("Loading…")]
    } else {
        rows.iter().map(|row| MenuItem::Label(row)).collect()
    }
}

fn permissions(mode: u32) -> String {
    (0..9)
        .rev()
        .map(|bit| {
            if mode & (1 << bit) == 0 {
                '-'
            } else {
                ['x', 'w', 'r'][bit % 3]
            }
        })
        .collect()
}
