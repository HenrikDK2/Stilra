use stilra_app::ui::{
    IconKind, Rect,
    widgets::{Brush, ItemPreview, TextField},
};

use files_core::bytes;
use files_ops::properties::Entry;

use super::{CAPTION, NAME, Page};
use crate::{State, copy::Field};

fn category_glyph(category: stilra_desktop_entries::FileCategory) -> IconKind {
    match category {
        stilra_desktop_entries::FileCategory::Archive => IconKind::ArchiveFile,
        stilra_desktop_entries::FileCategory::Video => IconKind::VideoFile,
        stilra_desktop_entries::FileCategory::Audio => IconKind::AudioFile,
        stilra_desktop_entries::FileCategory::Image => IconKind::ImageFile,
        stilra_desktop_entries::FileCategory::Text => IconKind::TextFile,
        stilra_desktop_entries::FileCategory::Executable => IconKind::Executable,
        stilra_desktop_entries::FileCategory::Other => IconKind::File,
    }
}

impl State {
    pub(super) fn general(&self, brush: &mut Brush, page: Page, zone: &stilra_time::TimeZone) {
        let entry = self.entry();
        self.location(brush, page, entry);
        self.usage(brush, page, entry);
        self.timestamps(brush, page, zone, entry);
    }

    pub(in super::super) fn entry(&self) -> Option<&Entry> {
        let [entry] = self.data.as_ref()?.entries.as_slice() else {
            return None;
        };

        Some(entry)
    }

    pub(super) fn identity(
        &self,
        brush: &mut Brush,
        page: Page,
        entry: Option<&Entry>,
        focused: bool,
    ) {
        let preview = Rect::new(page.0.x, page.0.y - 131, 64, 64);

        let data = self.data.as_deref();

        let artwork = if let Some(image) = data.and_then(|data| data.preview.as_ref()) {
            let (size, pixels) = image.raster();
            ItemPreview::Image(size, pixels)
        } else {
            let kind = if self.paths.len() > 1 || entry.is_some_and(|entry| entry.directory) {
                IconKind::Folder
            } else if data.is_some_and(|data| data.program) {
                IconKind::Executable
            } else {
                // Same classifier as the list; the header has no resolved type map.
                let name = self.paths.first().and_then(|path| path.file_name());
                name.and_then(|name| name.to_str())
                    .map_or(IconKind::File, |name| {
                        category_glyph(stilra_desktop_entries::file_category(name))
                    })
            };
            ItemPreview::Icon(kind, false)
        };
        artwork.paint_thumbnail(brush, preview);

        let name = page.name();

        if self.name_active() {
            TextField::new(name)
                .style(NAME)
                .paint(brush, &self.name, focused);
        } else {
            TextField::new(name)
                .style(NAME)
                .rounded(6, 6)
                .paint_inactive(
                    brush,
                    self.name.value(),
                    self.name_hover && self.can_edit_name(),
                );
        }

        if self.paths.len() == 1 {
            let description = if let Some(choices) = data.and_then(|data| data.choices.as_ref()) {
                data.and_then(|data| data.mime_description.as_ref())
                    .cloned()
                    .unwrap_or_else(|| choices.mime.clone())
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

            let subtitle = if entry.is_some_and(|entry| entry.regular) {
                format!("{description} · {}", bytes(self.usage.bytes))
            } else {
                description
            };
            brush.label_left(
                &subtitle,
                CAPTION,
                Rect {
                    x: name.x + 6,
                    y: name.bottom(),
                    height: 24,
                    ..name
                },
                brush.theme.text2,
            );
        }
    }

    fn location(&self, brush: &mut Brush, page: Page, entry: Option<&Entry>) {
        let data = self.data.as_deref();
        let location = self.paths[0].parent().unwrap_or(&self.paths[0]);
        let same_location = self
            .paths
            .iter()
            .all(|path| path.parent() == self.paths[0].parent());
        let extra = data.is_some_and(|data| data.choices.is_some())
            || entry.is_some_and(|entry| entry.link.is_some());
        let group = page.group(0, 1 + usize::from(extra));
        group.paint(brush, "Location");
        let group = group.pointer_tint(self.tint(super::Target::Containing));
        let open = same_location && self.paths[0].parent().is_some();
        let label = "Containing folder";
        if let Some(value) = location.to_str().filter(|_| same_location) {
            let row = group.property(0, label, value, 0).path();
            self.property(
                brush,
                Field::Folder,
                if open { row.button("Open") } else { row },
            );
        } else {
            let value = if same_location {
                location.to_string_lossy()
            } else {
                "Multiple folders".into()
            };
            group.path(brush, 0, label, &value, open.then_some("Open"));
        }

        if let Some(choices) = data.and_then(|data| data.choices.as_ref()) {
            let app = choices
                .default
                .as_ref()
                .map_or("None", |app| app.name.as_str());
            group
                .pointer_tint(self.tint(super::Target::DefaultApp))
                .value(brush, 1, "Opens with", app, Some("Change"));
        } else if let Some(target) = entry.and_then(|entry| entry.link.as_ref()) {
            if let Some(value) = target.to_str() {
                self.property(
                    brush,
                    Field::Link,
                    group.property(1, "Link target", value, 1).path(),
                );
            } else {
                group.value(brush, 1, "Link target", &target.to_string_lossy(), None);
            }
        }
    }

    fn usage(&self, brush: &mut Brush, page: Page, entry: Option<&Entry>) {
        let usage = self.usage;
        let show_count = self.paths.len() > 1
            || entry.is_some_and(|entry| entry.directory)
            || self.work.scanning;
        let group = page.group(128, 2 + usize::from(show_count));
        group.paint(brush, "Size");

        let status = if self.work.scanning {
            " so far"
        } else if usage.stopped {
            " (scan stopped)"
        } else if usage.incomplete {
            " (partial)"
        } else {
            ""
        };
        for (index, (label, size)) in [("Size", usage.bytes), ("Size on disk", usage.allocated)]
            .into_iter()
            .enumerate()
        {
            let value = format!("{}{status}", bytes(size));
            if self.work.scanning || self.data.is_none() {
                group.value(brush, index, label, &value, None);
            } else {
                self.property(
                    brush,
                    Field::Size(index),
                    group.property(index, label, &value, 2 + index),
                );
            }
        }

        if show_count {
            let contains = format!("{} files and {} folders", usage.files, usage.folders);
            if self.work.scanning || self.data.is_none() {
                group
                    .pointer_tint(self.tint(super::Target::StopScan))
                    .value(
                        brush,
                        2,
                        "Contains",
                        &contains,
                        self.work.scanning.then_some("Stop scan"),
                    );
            } else {
                self.property(
                    brush,
                    Field::Size(2),
                    group.property(2, "Contains", &contains, 4),
                );
            }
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
            let dates = [
                ("Created", entry.created),
                ("Modified", Some(entry.modified)),
                ("Accessed", Some(entry.accessed)),
            ];

            let offset = if entry.directory || self.work.scanning {
                300
            } else {
                256
            };
            let group = page.group(
                offset,
                dates.iter().filter(|(_, stamp)| stamp.is_some()).count(),
            );
            group.paint(brush, "Dates");

            for (index, (label, seconds)) in dates
                .into_iter()
                .filter_map(|(label, timestamp)| Some((label, timestamp?)))
                .enumerate()
            {
                let local = zone.local_time(seconds);
                let text = format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}",
                    local.date.year, local.date.month, local.date.day, local.hour, local.minute
                );
                self.property(
                    brush,
                    Field::Date(index),
                    group.property(index, label, &text, 5 + index),
                );
            }
        }
    }
}
