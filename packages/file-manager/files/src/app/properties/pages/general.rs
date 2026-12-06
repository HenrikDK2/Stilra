use stilra_app::ui::{
    IconKind, Rect,
    widgets::{Brush, LabeledInput},
};

use super::{BODY, CAPTION, Page, TITLE};
use crate::app::{list::bytes, properties::State};
use files_ops::properties::Entry;

impl State {
    pub(super) fn general(
        &self,
        brush: &mut Brush,
        page: Page,
        zone: &stilra_time::TimeZone,
        focused: bool,
    ) {
        let entry = self
            .data
            .as_ref()
            .and_then(|data| match data.entries.as_slice() {
                [entry] => Some(entry),
                _ => None,
            });

        self.identity(brush, page, entry, focused);
        self.location(brush, page, entry);
        self.usage(brush, page, entry);
        self.timestamps(brush, page, zone, entry);
    }

    fn identity(&self, brush: &mut Brush, page: Page, entry: Option<&Entry>, focused: bool) {
        let identity = page.row(0, 84);
        let preview = Rect {
            width: 126,
            ..identity
        };

        let data = self.data.as_deref();

        if let Some(image) = data.and_then(|data| data.preview.as_ref()) {
            let ratio = (f64::from(preview.width) / image.width as f64)
                .min(f64::from(preview.height) / image.height as f64);
            let fitted = preview.place(
                (image.width as f64 * ratio) as i32,
                (image.height as f64 * ratio) as i32,
                0.5,
                0.5,
            );
            brush
                .painter
                .image(fitted, 10, (image.width, image.height), &image.pixels);
        } else {
            brush.painter.fill(preview, 10, brush.theme.soft);

            let kind = if self.paths.len() > 1 || entry.is_some_and(|entry| entry.directory) {
                IconKind::Folder
            } else {
                IconKind::File
            };
            brush
                .painter
                .file_symbol(kind, preview, 46, brush.theme.accent_text);
        }

        let name = page.name();

        if self.paths.len() == 1 {
            LabeledInput::new(
                Rect {
                    y: name.y - 20,
                    height: name.height + 20,
                    ..name
                },
                "Name",
            )
            .paint_text(brush, &self.name, focused && self.name_active());

            let description = if let Some(choices) = data.and_then(|data| data.choices.as_ref()) {
                data.and_then(|data| data.mime_description.as_ref())
                    .map_or_else(
                        || choices.mime.clone(),
                        |label| format!("{label} · {}", choices.mime),
                    )
            } else if let Some(entry) = entry {
                if entry.directory {
                    "Folder"
                } else if entry.link.is_some() {
                    "Symbolic link"
                } else {
                    "File"
                }
                .into()
            } else {
                "Loading…".into()
            };
            brush.label_left(
                &description,
                CAPTION,
                Rect {
                    y: name.bottom() + 2,
                    height: 24,
                    ..name
                },
                brush.theme.text2,
            );
        } else {
            brush.label_left(
                &format!("{} selected items", self.paths.len()),
                TITLE,
                name,
                brush.theme.text1,
            );
        }
    }

    fn location(&self, brush: &mut Brush, page: Page, entry: Option<&Entry>) {
        let data = self.data.as_deref();
        page.line(brush, 99);
        let location = self.paths[0].parent().unwrap_or(&self.paths[0]);
        let same_location = self
            .paths
            .iter()
            .all(|path| path.parent() == self.paths[0].parent());
        page.form(105, 48).paint(
            brush,
            "Location",
            &if same_location {
                location.to_string_lossy()
            } else {
                "Multiple folders".into()
            },
            (same_location && self.paths[0].parent().is_some()).then_some("Open containing folder"),
        );

        if let Some(choices) = data.and_then(|data| data.choices.as_ref()) {
            let app = choices
                .default
                .as_ref()
                .map_or("None", |app| app.name.as_str());
            page.form(153, 48)
                .paint(brush, "Opens with", app, Some("Change…"));
        } else if let Some(target) = entry.and_then(|entry| entry.link.as_ref()) {
            page.form(153, 48)
                .paint(brush, "Link target", &target.to_string_lossy(), None);
        }
    }

    fn usage(&self, brush: &mut Brush, page: Page, entry: Option<&Entry>) {
        page.line(brush, 206);
        let usage = self.usage;

        let status = if self.work.scanning {
            " so far"
        } else if usage.stopped {
            " (scan stopped)"
        } else if usage.incomplete {
            " (partial)"
        } else {
            ""
        };
        page.form(213, 30).paint(
            brush,
            "Size",
            &format!("{}{status}", bytes(usage.bytes)),
            None,
        );
        page.form(243, 30).paint(
            brush,
            "Size on disk",
            &format!("{}{status}", bytes(usage.allocated)),
            None,
        );

        if self.paths.len() > 1 || entry.is_some_and(|entry| entry.directory) || self.work.scanning
        {
            let contains = format!("{} files and {} folders", usage.files, usage.folders);
            page.form(273, 34).paint(
                brush,
                "Contains",
                &contains,
                self.work.scanning.then_some("Stop scan"),
            );
        }
    }

    fn timestamps(
        &self,
        brush: &mut Brush,
        page: Page,
        zone: &stilra_time::TimeZone,
        entry: Option<&Entry>,
    ) {
        if let Some(entry) = entry {
            page.line(brush, 314);

            for (index, (label, timestamp)) in [
                ("Created", entry.created),
                ("Modified", Some(entry.modified)),
                ("Accessed", Some(entry.accessed)),
            ]
            .into_iter()
            .enumerate()
            {
                let text = timestamp.map_or_else(
                    || "Unavailable".into(),
                    |seconds| {
                        let local = zone.local_time(seconds);
                        format!(
                            "{:04}-{:02}-{:02} {:02}:{:02}",
                            local.date.year,
                            local.date.month,
                            local.date.day,
                            local.hour,
                            local.minute
                        )
                    },
                );
                page.form(321 + 28 * index as i32, 28)
                    .paint(brush, label, &text, None);
            }
        } else if self.data.is_none() {
            brush.label_left(
                "Reading selection…",
                BODY,
                page.row(321, 28),
                brush.theme.text2,
            );
        }
    }
}
