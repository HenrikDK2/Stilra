//! Paint with the panel's service-card grammar: header with a switch, 36 px
//! icon rows, headed groups and pages with Back.
use super::{
    Focus, Hit, Line, Question, Sharing,
    place::Placed,
    rows::{account_row, device_row, dropdown, here_row, icon_label, person, property, secret_row},
};
use stilra_app::ui::{
    Brush, IconKind, Rect, Theme,
    interact::State,
    text::Style,
    widgets::{
        DialogActions, Disclosure, Modal, Row, ServiceCard, TextField, paint_back_heading,
        paint_group,
    },
};

pub(super) const LABEL: Style = Style::new(14, 400);
/// The least width of a row's dropdown trigger.
pub(super) const CHOICE: i32 = 148;

/// The dropdown trigger of a row, `width` wide at its trailing edge.
pub(super) fn choice(row: Rect, width: i32) -> Rect {
    row.place(width, 30, 1., 0.5)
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
        let placed = self.place(brush.text, bounds);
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
            let width = placed.widths[index];
            match placed.fade(index) {
                Some(amount) => self.fading(brush, (index, *row, line), (state, width), amount),
                None => self.line(brush, (index, *row, line), (state, width)),
            }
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
        } else if self.off().is_some() {
            "Sharing is off"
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

    /// A line that is still appearing: clipped to its growing row, with the
    /// foreground faded, laid out at full height.
    fn fading(
        &self,
        brush: &mut Brush,
        (index, row, line): (usize, Rect, &Line),
        (state, width): (State, i32),
        amount: f32,
    ) {
        let clip = brush.painter.clip();
        brush.painter.set_clip(clip.intersection(row));
        let theme = faded(brush.theme, amount);
        let mut faint = Brush {
            painter: &mut *brush.painter,
            text: &mut *brush.text,
            theme: &theme,
        };
        let full = Rect {
            height: line.height(),
            ..row
        };
        self.line(&mut faint, (index, full, line), (state, width));
        brush.painter.set_clip(clip);
    }

    fn line(
        &self,
        brush: &mut Brush,
        (index, row, line): (usize, Rect, &Line),
        (state, width): (State, i32),
    ) {
        let theme = brush.theme;
        let tint = self.tint(Hit::Line(index));
        let copied = self
            .copied
            .filter(|(line, ..)| *line == index)
            .map(|(_, feedback, _)| feedback);
        match line {
            Line::Property(icon, label, value) => {
                property(brush, (index, row), (*icon, label, value), (state, copied));
            }
            Line::Network(name, value) => {
                property(
                    brush,
                    (index, row),
                    (IconKind::Plug, name, value),
                    (state, copied),
                );
            }
            Line::Account(account) => account_row(brush, (index, row), account, (state, copied)),
            Line::Secret(secret) => secret_row(brush, (index, row), secret, (state, copied)),
            Line::Available(value) => {
                icon_label(brush, row, IconKind::Ethernet, "Available on", width);
                dropdown(brush, row, value, (state, tint, width));
            }
            Line::Here(name, private, wifi) => {
                here_row(brush, row, (name, *private, *wifi), (state, tint, width));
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
                person(brush, row, (name, note, *access), (state, tint, width));
            }
            Line::Add => {
                Row::choice(row, "Add person", 0)
                    .style(LABEL)
                    .leading_icon(Some(IconKind::Plus))
                    .highlight_active()
                    .pointer_tint(tint)
                    .paint(brush, state);
            }
            Line::Retry => {
                Row::choice(row, "Retry", 0)
                    .style(LABEL)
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
                waiting,
                name,
                seen,
                ..
            } => {
                let value = if *waiting { "Waiting" } else { "Allowed" };
                device_row(brush, row, (name, seen), (value, state, tint, width));
            }
            Line::Banned(_, name, when) => {
                device_row(brush, row, (name, when), ("Blocked", state, tint, width))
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

/// The foreground tokens of `theme` at `amount` opacity.
fn faded(theme: &Theme, amount: f32) -> Theme {
    let mut theme = theme.clone();
    for color in [
        &mut theme.accent,
        &mut theme.ink,
        &mut theme.accent_text,
        &mut theme.soft,
        &mut theme.text1,
        &mut theme.text2,
        &mut theme.text3,
        &mut theme.card,
        &mut theme.hover,
        &mut theme.separator,
        &mut theme.border,
        &mut theme.highlight,
        &mut theme.focus,
        &mut theme.danger,
    ] {
        color.alpha = (f32::from(color.alpha) * amount.clamp(0., 1.)).round() as u8;
    }
    theme
}
