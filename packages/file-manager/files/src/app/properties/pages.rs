mod general;
pub(super) mod permissions;

use stilra_app::ui::{
    Rect,
    interact::State as Interaction,
    text::Style,
    widgets::{Brush, Button, DialogFrame, FormRow, Tabs, capacity_bar},
};

use super::{State, TABS, picker};
use crate::app::list::bytes;

pub(super) const BODY: Style = Style::new(14, 450);
pub(super) const CAPTION: Style = Style::new(12, 450);
pub(super) const TITLE: Style = Style::new(14, 650);

#[derive(Clone, Copy)]
pub(super) struct Page(pub Rect);

impl Page {
    pub fn row(self, offset: i32, height: i32) -> Rect {
        Rect::new(self.0.x, self.0.y + offset, self.0.width, height)
    }

    pub fn form(self, offset: i32, height: i32) -> FormRow {
        FormRow::new(self.row(offset, height))
    }

    pub fn line(self, brush: &mut Brush, offset: i32) {
        brush
            .painter
            .line(self.row(offset, 1), brush.theme.separator);
    }

    pub fn name(self) -> Rect {
        let left = self.0.x + 140;
        Rect::new(left, self.0.y + 21, (self.0.right() - left).max(0), 34)
    }

    pub fn owner(self, group: bool) -> Rect {
        let width = (self.0.width - 14).max(0) / 2;
        let left = self.0.x + if group { width + 14 } else { 0 };

        Rect::new(left, self.0.y + 47, width, 38)
    }

    pub fn permission(self, class: usize, right: usize) -> Rect {
        let labels = self.0.width * 2 / 5;
        let cell = (self.0.width - labels) / 3;

        Rect::new(
            self.0.x + labels + right as i32 * cell,
            self.0.y + 176 + class as i32 * 46,
            cell,
            46,
        )
    }
}

pub(super) fn button(brush: &mut Brush, area: Rect, label: &str, primary: bool, disabled: bool) {
    let button = Button::new(area, label);
    let button = if primary { button.primary() } else { button };
    button.paint(
        brush,
        Interaction {
            disabled,
            ..Default::default()
        },
    );
}

pub(super) fn footer_button(frame: DialogFrame, primary: bool) -> Rect {
    let area = frame.footer();

    if primary {
        area.place(154, 34, 1., 0.5)
    } else {
        Rect::new(area.right() - 230, area.y, 68, 34)
    }
}

impl State {
    pub(super) fn paint(
        &self,
        brush: &mut Brush,
        frame: DialogFrame,
        zone: &stilra_time::TimeZone,
        focused: bool,
    ) {
        frame.paint(brush, &self.title());
        Tabs::new(frame.tabs(), TABS, self.tab).paint(brush);
        let page = Page(frame.content());

        if let Some(picker) = &self.picker {
            picker.paint(brush, self, page);
        } else {
            match self.tab {
                0 => self.general(brush, page, zone, focused),
                1 => self.permissions(brush, page),
                2 => self.details(brush, page),
                _ => self.storage(brush, page),
            }
        }

        if let Some(error) = &self.error {
            let area = page.row(page.0.height - 2, 22);
            brush.label_ellipsized(error, CAPTION, area, brush.theme.danger);
        }

        button(brush, footer_button(frame, false), "Close", false, false);

        if self.picker.is_none() {
            match self.tab {
                0 if self.paths.len() == 1 => {
                    let same = self.name.value() == super::filename(&self.paths[0]);
                    button(
                        brush,
                        footer_button(frame, true),
                        "Save name",
                        true,
                        same || self.work.editing,
                    );
                }
                1 => button(
                    brush,
                    footer_button(frame, true),
                    "Apply permissions",
                    true,
                    self.changed_mask == 0 || self.work.editing,
                ),
                _ => {}
            }
        }
    }

    fn details(&self, brush: &mut Brush, page: Page) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        let mut offset = 0;

        for line in data.details.iter().take(6) {
            if let Some((label, value)) = line.split_once("  ") {
                page.form(offset, 30).paint(brush, label, value, None);
                offset += 30;
            }
        }

        if offset == 0 {
            brush.label_left(
                "No media details available",
                BODY,
                page.row(0, 30),
                brush.theme.text2,
            );
        }

        if data.entries.len() != 1 || !data.entries[0].regular {
            return;
        }

        page.line(brush, 202);
        brush.label_left("Checksum", TITLE, page.row(211, 32), brush.theme.text1);
        page.form(244, 44)
            .paint(brush, "SHA-256", "", Some("Calculate"));
        page.form(288, 44)
            .paint(brush, "MD5", "", Some("Calculate"));
        let message = if self.work.editing {
            "Calculating…"
        } else {
            &self.checksum
        };
        brush.label_ellipsized(message, CAPTION, page.row(339, 32), brush.theme.text1);
    }

    fn storage(&self, brush: &mut Brush, page: Page) {
        let Some(data) = self.data.as_ref() else {
            return;
        };

        let Some(storage) = data.storage.get(self.storage_index) else {
            brush.label_left(
                "Filesystem information unavailable",
                BODY,
                page.row(0, 30),
                brush.theme.text2,
            );
            return;
        };

        let count = data.storage.len();

        let heading = if count > 1 {
            format!("Filesystem {} of {count}", self.storage_index + 1)
        } else {
            "Filesystem usage".to_owned()
        };
        page.form(0, 40).paint(
            brush,
            &heading,
            "",
            (count > 1).then_some("Next filesystem"),
        );
        capacity_bar(
            brush,
            page.row(48, 6),
            storage.space.map(|space| (space.available, space.total)),
        );

        if let Some(space) = storage.space {
            page.form(64, 32).paint(
                brush,
                "Used",
                &bytes(space.total.saturating_sub(space.available)),
                None,
            );
            page.form(96, 32)
                .paint(brush, "Available", &bytes(space.available), None);
            page.form(128, 32)
                .paint(brush, "Total", &bytes(space.total), None);
        }

        page.line(brush, 175);
        page.form(184, 32)
            .paint(brush, "Filesystem", &storage.filesystem, None);
        page.form(216, 32)
            .paint(brush, "Mount point", &storage.mount.to_string_lossy(), None);
        page.form(248, 32)
            .paint(brush, "Device", &storage.device.to_string_lossy(), None);
        page.form(280, 32).paint(
            brush,
            "Drive",
            storage.drive.as_deref().unwrap_or("Unavailable"),
            None,
        );
    }

    pub(super) fn open_picker(&mut self, kind: picker::Kind) {
        if let Some(data) = &self.data {
            self.picker = Some(picker::Picker::new(kind, data));
        }

        self.editing_name = false;
    }
}
