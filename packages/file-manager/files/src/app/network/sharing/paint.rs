//! Paint with the panel's service-card grammar: header with a switch, 36 px
//! icon rows, headed groups and pages with Back.
use super::{Focus, Hit, Line, Question, Sharing, place::Placed};
use files_ops::devices::sharing::Access;
use stilra_app::ui::{
    Brush, IconKind, Rect,
    interact::State,
    text::Style,
    widgets::{
        CopyFeedback, DialogActions, Disclosure, Dropdown, Modal, PropertyRow, Row, ServiceCard,
        TextField, paint_back_heading, paint_group,
    },
};

const LABEL: Style = Style::new(14, 400);
const CHOICE: i32 = 148;

pub(super) fn choice(row: Rect) -> Rect {
    row.place(CHOICE, 30, 1., 0.5)
}

impl Sharing {
    fn state(&self, hit: Hit, focus: bool) -> State {
        State {
            focus,
            hover: self.pointer.hovered() == Some(hit),
            pressed: self.pointer.pressed() == Some(hit),
            disabled: self.pending.is_some(),
            ..State::default()
        }
    }

    fn tint(&self, hit: Hit) -> f32 {
        self.pointer.amount(hit, self.sample)
    }

    pub(in crate::app::network) fn paint(&self, brush: &mut Brush, bounds: Rect) {
        if self.status.is_none() {
            return;
        }
        let placed = self.place(bounds);
        let area = placed.area;
        brush.shadowed_panel_glass(area, 12, 12, brush.theme.popover);
        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(area));
        if let Some(Line::Back(title)) = placed.rows.first().map(|(_, l)| l) {
            let state = self.state(Hit::Line(0), self.focus == Focus::Line(0));
            paint_back_heading(brush, area, title, state);
        } else {
            self.header(brush, area);
        }
        for (index, (row, line)) in placed.rows.iter().enumerate() {
            let selected = self.popup.as_ref().is_some_and(|p| p.line == index);
            let mut state = self.state(Hit::Line(index), self.focus == Focus::Line(index));
            state.selected = selected;
            self.line(brush, index, *row, line, state);
        }
        self.footer(brush, &placed);
        brush.painter.set_clip(clip);
        self.paint_popup(brush, &placed, bounds);
    }

    fn header(&self, brush: &mut Brush, area: Rect) {
        let card = ServiceCard(area);
        let switch = self.switch(area);
        let on = self.shared() || self.starting() || self.question == Some(Question::Ask);
        let status = if self.starting() {
            "Sharing…"
        } else if self.shared() {
            "Shared"
        } else {
            "Not shared"
        };
        let title = if switch.is_some() {
            card.title()
        } else {
            Rect::from_edges(
                card.title().x,
                card.title().y,
                area.right() - 16,
                card.title().bottom(),
            )
        };
        brush.label_right(status, Style::new(12, 400), title, brush.theme.text2);
        let name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let width = (title.width - brush.text.measure(status, Style::new(12, 400)) - 12).max(0);
        let switch = switch.map(|_| {
            let state = self.state(Hit::Switch, self.focus == Focus::Switch);
            (on, state, self.tint(Hit::Switch))
        });
        card.paint_header(brush, "", IconKind::Folder, switch);
        let label = Rect { width, ..title };
        brush.label_left(name, Style::new(15, 400), label, brush.theme.text1);
    }

    fn line(&self, brush: &mut Brush, index: usize, row: Rect, line: &Line, state: State) {
        let theme = brush.theme;
        let tint = self.tint(Hit::Line(index));
        let copied = self
            .copied
            .filter(|(line, ..)| *line == index)
            .map(|(_, feedback, _)| feedback);
        match line {
            Line::Property(icon, label, value) => {
                let mut property = PropertyRow::new(row, label, value, 200 + index).icon(*icon);
                if *label == "Address" {
                    property = property.value_style(Style::new(14, 500)).ink(theme.text1);
                }
                property
                    .feedback(copied.unwrap_or(CopyFeedback::Idle))
                    .paint(brush, state);
            }
            Line::Secret(secret) => secret_row(brush, (index, row), secret, (state, copied)),
            Line::Available(value) => {
                icon_label(brush, row, IconKind::Ethernet, "Available on");
                dropdown(brush, row, value, state, tint);
            }
            Line::Here(name, private, wifi) => {
                let icon = if *wifi {
                    IconKind::Wifi(3)
                } else {
                    IconKind::Ethernet
                };
                icon_label(brush, row, icon, name);
                let value = if *private { "Private" } else { "Public" };
                dropdown(brush, row, value, state, tint);
            }
            Line::Group(title) => {
                paint_group(
                    brush,
                    Rect {
                        y: row.y + 4,
                        height: row.height - 4,
                        ..row
                    },
                    title,
                    "",
                );
            }
            Line::Person {
                name, note, access, ..
            } => {
                person(brush, row, (name, note, *access), (state, tint));
            }
            Line::Add => {
                Row::choice(row, "Add person", 0)
                    .style(LABEL)
                    .leading_icon(Some(IconKind::Plus))
                    .highlight_active()
                    .pointer_tint(tint)
                    .paint(brush, state);
            }
            Line::Field => {
                if let Some(edit) = &self.name {
                    let field = Rect::new(row.x + 22, row.y + 2, row.width - 22, row.height - 4);
                    TextField::new(field).placeholder("Name, then Enter").paint(
                        brush,
                        edit,
                        state.focus,
                    );
                }
            }
            Line::Disclosure(open) => {
                let rect = Rect::new(row.x + 4, row.y + 2, row.width - 8, row.height - 4);
                Disclosure::new(rect, "Addresses and this network", *open).paint(brush, state);
            }
            Line::Device {
                device, waiting, ..
            } => {
                let value = if *waiting { "Waiting" } else { "Allowed" };
                device_row(brush, row, *device, "", (value, state, tint));
            }
            Line::Banned(device, when) => {
                device_row(brush, row, *device, when, ("Blocked", state, tint))
            }
            Line::Back(_) => {}
            Line::Title(text) => {
                brush.label_left(text, Style::new(15, 500), row.inset(6), theme.text1)
            }
            Line::Note(text) => {
                let area = Rect::new(row.x + 6, row.y + 6, row.width - 12, row.height - 12);
                Modal::paint_body(brush, text, area, 2);
            }
            Line::Caption(text) => {
                let area = Rect {
                    x: row.x + 6,
                    width: row.width - 12,
                    ..row
                };
                brush.label_left(text, Style::new(13, 400), area, theme.text2);
            }
        }
    }

    fn footer(&self, brush: &mut Brush, placed: &Placed) {
        let (Some(buttons), Some(question)) = (placed.buttons, &self.question) else {
            return;
        };
        let (submit, cancel, destructive) = match question {
            Question::Stop => ("Stop sharing", "Cancel", true),
            Question::Ask => ("Yes", "Not this one", false),
            Question::Trust => ("Make private", "Cancel", true),
            Question::Risk(_) => ("Share there", "Cancel", true),
        };
        let focus = match self.focus {
            Focus::Button(index) => Some(index),
            _ => None,
        };
        DialogActions::new(submit)
            .cancel(cancel)
            .destructive(destructive)
            .focus(focus)
            .hover(self.pointer.hovered().and_then(|h| match h {
                Hit::Button(index) => Some(index),
                _ => None,
            }))
            .pointer_tint([self.tint(Hit::Button(0)), self.tint(Hit::Button(1))])
            .paint_in(brush, buttons);
    }
}

fn icon_label(brush: &mut Brush, row: Rect, icon: IconKind, label: &str) {
    Row::choice(row, label, 0)
        .style(LABEL)
        .leading_icon(Some(icon))
        .highlight_active()
        .trailing_space(CHOICE)
        .paint(brush, State::default());
}

fn dropdown(brush: &mut Brush, row: Rect, label: &str, state: State, tint: f32) {
    let state = State {
        disabled: false,
        ..state
    };
    Dropdown::new(choice(row), 4)
        .in_menu(row)
        .paint_feedback(brush, label, state, Some(tint));
}

fn device_row(
    brush: &mut Brush,
    row: Rect,
    device: files_ops::devices::sharing::Device,
    detail: &str,
    (value, state, tint): (&str, State, f32),
) {
    let name = super::lines::device_name(device);
    Row::choice(row, &name, 0)
        .style(Style::new(13, 400))
        .leading_icon(Some(IconKind::Monitor))
        .detail(detail)
        .trailing_space(CHOICE)
        .paint(brush, State::default());
    dropdown(brush, row, value, state, tint);
}

fn secret_row(
    brush: &mut Brush,
    (index, row): (usize, Rect),
    secret: &str,
    (state, copied): (State, Option<CopyFeedback>),
) {
    let row = Rect {
        x: row.x + 16,
        width: row.width - 16,
        ..row
    };
    PropertyRow::new(row, "Password", secret, 200 + index)
        .icon(IconKind::Lock)
        .value_style(Style::mono(13))
        .feedback(copied.unwrap_or(CopyFeedback::Idle))
        .paint(brush, state);
}

/// One line per person: name, a quiet note and their permission.
fn person(
    brush: &mut Brush,
    row: Rect,
    (name, note, access): (&str, &str, Access),
    (state, tint): (State, f32),
) {
    let theme = brush.theme;
    let label = Rect::from_edges(row.x + 28, row.y, choice(row).x - 8, row.bottom());
    let ink = if note == "Blocked" {
        theme.text3
    } else {
        theme.text1
    };
    brush.label_left(name, LABEL, label, ink);
    let after = Rect {
        x: label.x + brush.text.measure(name, LABEL) + 10,
        ..label
    };
    brush.label_left(note, Style::new(12, 400), after, theme.text2);
    let value = if access == Access::ReadWrite {
        "Can edit"
    } else {
        "Can view"
    };
    dropdown(brush, row, value, state, tint);
}
