use crate::{
    body::{BODY, paint_body},
    config::Config,
};

use stilra_notifications::{Notification, Notifications};
use stilra_ui::{
    Rect, Text, TextEdit,
    interact::{Focus, Interact},
    text::Style,
    widgets::{Brush, Button, Kind, TextField, progress_bar},
};

const PAD: i32 = 12;
const GAP: i32 = 8;
const ART: i32 = 48;
const TITLE: Style = Style::new(15, 550);
const APP: Style = Style::new(12, 400);

#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    Invoke(u32, String),
    Dismiss(u32),
    Reply(u32, String),
}

pub struct Target {
    pub area: Rect,
    pub command: Command,
    pub label: Option<String>,
}

struct Card {
    id: u32,
    area: Rect,
    content: Rect,
    title: Vec<String>,
    body: Vec<String>,
    reply: Option<Rect>,
    progress: Option<Rect>,
}

#[derive(Default)]
pub struct Stack {
    cards: Vec<Card>,
    pub targets: Vec<Target>,
    pub width: i32,
    pub height: i32,
}

impl Stack {
    pub fn layout(
        config: &Config,
        history: &Notifications,
        text: &mut Text,
        output: (i32, i32),
        reply: Option<u32>,
    ) -> Self {
        let width = config.width.min(output.0 - 2 * config.margin).max(0);
        let room = output.1 - 2 * config.margin;

        if width < 100 || room < 88 {
            return Self::default();
        }

        let mut stack = Self {
            width,
            ..Self::default()
        };

        for item in history.toasts().take(config.count) {
            let top = if stack.height == 0 {
                0
            } else {
                stack.height + GAP
            };

            let inset = if item.image.is_some() && width >= 176 {
                ART + PAD
            } else {
                0
            };
            let content = Rect::new(PAD + inset, top + PAD, width - 2 * PAD - inset, 0);
            let is_reply = reply == Some(item.id);

            let app_height = if item.app.is_empty() {
                0
            } else {
                APP.line() + 2
            };
            let title = text.wrap(&item.summary, TITLE, content.width, 2).to_vec();
            let title_height = TITLE.line() * title.len() as i32;
            let extra = 32
                + GAP
                + if is_reply { 36 } else { 0 }
                + if item.progress.is_some() { 22 } else { 0 };
            let available =
                (room - top - 2 * PAD - extra - app_height - title_height - 4).max(0) / BODY.line();
            let body = if available > 0 && !item.body.is_empty() {
                let style = if item.body_spans.iter().any(|span| span.bold) {
                    BODY.with_weight(600)
                } else {
                    BODY
                };
                text.wrap(&item.body, style, content.width, available.min(4) as usize)
                    .to_vec()
            } else {
                vec![]
            };
            let copy_height = app_height
                + title_height
                + if body.is_empty() {
                    0
                } else {
                    4 + BODY.line() * body.len() as i32
                };
            let area = Rect::new(
                0,
                top,
                width,
                2 * PAD + copy_height.max(if inset > 0 { ART } else { 0 }) + extra,
            );

            if area.bottom() > room {
                break;
            }

            let row = Rect::new(PAD, area.bottom() - PAD - 32, width - 2 * PAD, 32);
            let reply = is_reply.then(|| Rect::new(PAD, row.y - 36, row.width, 32));
            let progress = item.progress.map(|_| {
                Rect::new(
                    PAD,
                    row.y - 22 - if is_reply { 36 } else { 0 },
                    row.width - 44,
                    5,
                )
            });
            stack.actions(item, area, row, is_reply);

            stack.height = area.bottom();
            stack.cards.push(Card {
                id: item.id,
                area,
                content,
                title,
                body,
                reply,
                progress,
            });
        }

        stack
    }

    fn actions(&mut self, item: &Notification, area: Rect, row: Rect, is_reply: bool) {
        let available_actions = (row.width / 80).clamp(2, 3) as usize;
        let mut labels: Vec<_> = item
            .actions
            .iter()
            .filter(|action| {
                !action.label.is_empty() && (!is_reply || action.key != "inline-reply")
            })
            .take(available_actions - 1 - usize::from(is_reply))
            .map(|action| {
                (
                    action.label.clone(),
                    Command::Invoke(item.id, action.key.clone()),
                )
            })
            .collect();
        if is_reply {
            labels.push(("Send".into(), Command::Reply(item.id, String::new())));
        }

        labels.push(("Dismiss".into(), Command::Dismiss(item.id)));
        let count = labels.len() as i32;
        let button_width = ((row.width - GAP * (count - 1)) / count).min(112);

        for (index, (label, command)) in labels.into_iter().enumerate() {
            let area = Rect::new(
                row.x + index as i32 * (button_width + GAP),
                row.y,
                button_width,
                row.height,
            );
            self.targets.push(Target {
                area,
                command,
                label: Some(label),
            });
        }

        if item.actions.iter().any(|action| action.key == "default") {
            let area = Rect::new(area.x, area.y, area.width, row.y - area.y);
            self.targets.push(Target {
                area,
                command: Command::Invoke(item.id, "default".into()),
                label: None,
            });
        }
    }

    pub fn hit(&self, x: f64, y: f64) -> Option<usize> {
        self.targets.iter().position(|target| {
            let area = target.area;
            x >= f64::from(area.x)
                && x < f64::from(area.right())
                && y >= f64::from(area.y)
                && y < f64::from(area.bottom())
        })
    }

    pub fn paint(
        &self,
        brush: &mut Brush,
        history: &Notifications,
        pointer: &Interact,
        focus: &Focus,
        edit: &TextEdit,
    ) {
        for card in &self.cards {
            let Some(item) = history.history().iter().find(|item| item.id == card.id) else {
                continue;
            };

            brush.popover(card.area, 8, false);
            let mut top = card.content.y;

            if !item.app.is_empty() {
                brush.label_left(
                    &item.app,
                    APP,
                    Rect::new(card.content.x, top, card.content.width, APP.line()),
                    brush.theme.text2,
                );
                top += APP.line() + 2;
            }

            for line in &card.title {
                brush.label_left(
                    line,
                    TITLE,
                    Rect::new(card.content.x, top, card.content.width, TITLE.line()),
                    brush.theme.text1,
                );
                top += TITLE.line();
            }

            top += 4;
            let mut offset = 0;

            for line in &card.body {
                let area = Rect::new(card.content.x, top, card.content.width, BODY.line());
                paint_body(brush, item, line, area, &mut offset);
                top += BODY.line();
            }

            if let Some(image) = item.image.as_ref().filter(|_| card.content.x > PAD) {
                let area = Rect::new(PAD, card.content.y, ART, ART);
                image.paint(|size, pixels| brush.painter.image_fit(area, 6, size, pixels));
            }

            if let Some((area, value)) = card.progress.zip(item.progress) {
                progress_bar(brush, area, f64::from(value) / 100.);
                let label = Rect::new(area.right() + 4, area.y - 6, 40, APP.line());
                brush.label_right(&format!("{value}%"), APP, label, brush.theme.text2);
            }

            if let Some(area) = card.reply {
                TextField::new(area)
                    .placeholder("Reply")
                    .paint(brush, edit, true);
            }
        }

        for (index, target) in self.targets.iter().enumerate() {
            if let Some(label) = &target.label {
                let mut state = pointer.state(index);
                state.focus = focus.current() == Some(index);

                let tint = match (state.hover, state.pressed) {
                    (true, true) => 1.,
                    (true, false) => 0.65,
                    (false, _) => 0.,
                };

                let fill = brush.theme.card;
                Button::new(target.area, label)
                    .kind(Kind::Plain)
                    .fill(fill)
                    .radius(8)
                    .pointer_tint(tint)
                    .paint(brush, state);
            }
        }
    }
}
