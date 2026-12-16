pub(super) mod details;
mod general;
pub(super) mod permissions;

use stilra_app::ui::{
    Rect,
    interact::State as Interaction,
    text::Style,
    widgets::{
        Brush, Button, DialogFrame, FormRow, PropertyRow, SettingsGroup, Tabs, capacity_bar,
    },
};

use super::{State, actions::Target, copy::Field, picker};
use crate::app::list::bytes;

pub(super) const BODY: Style = Style::new(14, 400);
pub(super) const CAPTION: Style = Style::new(13, 400);
pub(super) const NAME: Style = Style::new(21, 400);

#[derive(Clone, Copy)]
pub(super) struct Page(pub Rect);

impl Page {
    pub fn row(self, offset: i32, height: i32) -> Rect {
        Rect::new(self.0.x, self.0.y + offset, self.0.width, height)
    }

    pub fn form(self, offset: i32, height: i32) -> FormRow {
        FormRow::new(self.row(offset, height))
    }

    pub fn group(self, offset: i32, count: usize) -> SettingsGroup {
        SettingsGroup::new(self.row(offset, 0), count)
    }

    pub fn name(self) -> Rect {
        let left = self.0.x + 76;
        Rect::new(left, self.0.y - 126, (self.0.right() - left).max(0), 36)
    }

    pub fn owner(self, group: bool) -> Rect {
        self.group(0, 2).action(usize::from(group))
    }

    pub fn permission(self, class: usize, right: usize) -> Rect {
        let labels = self.0.width * 2 / 5;
        let cell = (self.0.width - labels) / 3;

        Rect::new(
            self.0.x + labels + right as i32 * cell,
            self.group(128, 4).row(class + 1).y,
            cell,
            SettingsGroup::ROW_HEIGHT,
        )
    }
}

pub(super) fn button(
    brush: &mut Brush,
    area: Rect,
    label: &str,
    primary: bool,
    disabled: bool,
    tint: f32,
) {
    let button = Button::new(area, label).pointer_tint(tint);
    let button = if primary { button.primary() } else { button };
    button.paint(
        brush,
        Interaction {
            disabled,
            ..Default::default()
        },
    );
}

pub(super) fn footer_button(frame: DialogFrame) -> Rect {
    frame.footer().place(154, 34, 1., 0.5)
}

impl State {
    pub(super) fn paint(
        &self,
        brush: &mut Brush,
        frame: DialogFrame,
        zone: &stilra_time::TimeZone,
        focused: bool,
    ) {
        self.copy.begin();
        frame.paint(brush, "Properties", self.tint(Target::Close));
        let title = frame.title_bar();
        self.copy.status.feedback().paint(
            brush,
            Rect {
                width: frame.close().x - 12 - title.x,
                ..title
            },
        );
        let page = Page(frame.content());
        self.identity(brush, page, self.entry(), focused);
        let (labels, order) = self.visible_tabs();
        Tabs::new(frame.tabs(), &labels, self.tab_position())
            .paint_feedback(brush, |position| self.tint(Target::Tab(order[position])));

        if let Some(picker) = &self.picker {
            picker.paint(brush, self, page);
        } else {
            match self.tab {
                0 => self.general(brush, page, zone),
                1 => self.permissions(brush, page),
                2 => self.details(brush, page),
                _ => self.storage(brush, page),
            }
        }

        if let Some(error) = &self.error {
            let top = if self.tab == 2 {
                self.details_height()
            } else {
                page.0.height - 2
            };
            let area = page.row(top, 24);
            brush.label_left(error, CAPTION, area, brush.theme.danger);
        }

        if self.tab == 1 && self.changed_mask != 0 {
            button(
                brush,
                footer_button(frame),
                "Apply permissions",
                true,
                self.work.editing,
                self.tint(Target::Apply),
            );
        }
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
        page.form(0, 40)
            .pointer_tint(self.tint(Target::Storage))
            .paint(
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

        let mut property = |index: usize, label: &str, value: &str, copyable: bool| {
            let offset = 64 + index as i32 * 32 + if index >= 3 { 24 } else { 0 };
            let area = page.row(offset, 32);
            page.form(offset, 32).paint(brush, label, "", None);
            let column = area.place(area.width * 2 / 3, area.height, 1., 0.);
            if copyable {
                let row = PropertyRow::value(column, value, index)
                    .value_style(BODY)
                    .ink(brush.theme.text1);
                self.property(
                    brush,
                    Field::Storage(index),
                    if matches!(index, 4 | 5) {
                        row.path()
                    } else {
                        row
                    },
                );
            } else {
                brush.label_right(value, BODY, column.inset(6), brush.theme.text1);
            }
        };
        if let Some(space) = storage.space {
            property(
                0,
                "Used",
                &bytes(space.total.saturating_sub(space.available)),
                true,
            );
            property(1, "Available", &bytes(space.available), true);
            property(2, "Total", &bytes(space.total), true);
        }
        property(3, "Filesystem", &storage.filesystem, true);
        property(
            4,
            "Mount point",
            &storage.mount.to_string_lossy(),
            storage.mount.to_str().is_some(),
        );
        // Remote mount sources can include credentials. Only export local device paths.
        property(
            5,
            "Device",
            &storage.device.to_string_lossy(),
            storage.device.to_str().is_some() && storage.device.starts_with("/dev"),
        );
        property(
            6,
            "Drive",
            storage.drive.as_deref().unwrap_or("Unavailable"),
            storage.drive.is_some(),
        );
    }

    pub(super) fn open_picker(&mut self) {
        self.copy = Default::default();
        if let Some(data) = &self.data {
            self.picker = Some(picker::Picker::new(data));
        }

        self.editing_name = false;
    }
}
