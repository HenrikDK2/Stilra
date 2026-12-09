use crate::{body::BODY, config::Config, motion::Pose};

use stilra_notifications::{Notification, Notifications};
use stilra_ui::{Rect, Text, text::Style};

pub const PAD: i32 = 12;
pub const GAP: i32 = 8;
pub const ART: i32 = 48;
pub const MORE_HEIGHT: i32 = 32;
/// Card id of the collapsed "+N more" card.
pub const MORE_ID: u32 = u32::MAX;
pub const TITLE: Style = Style::new(15, 550);
pub const APP: Style = Style::new(12, 400);

#[derive(Clone, PartialEq, Eq)]
pub enum Command {
    Invoke(u32, String),
    Dismiss(u32),
    Reply(u32, String),
    /// Reveal the next popups hidden behind the "+N more" card.
    More,
}

/// Popups one click on "+N more" reveals.
pub const REVEAL_STEP: usize = 3;

#[derive(Clone)]
pub struct Target {
    pub card: u32,
    pub area: Rect,
    pub command: Command,
    pub label: Option<String>,
}

#[derive(Clone)]
pub struct Card {
    pub id: u32,
    pub area: Rect,
    pub content: Rect,
    pub title: Vec<String>,
    pub body: Vec<String>,
    pub reply: Option<Rect>,
    pub progress: Option<Rect>,
    /// Hidden notifications this collapsed card stands for.
    pub more: Option<usize>,
    pub alpha: u8,
    pub timer: Option<Rect>,
}

impl Card {
    fn shifted(&self, dx: i32, dy: i32, alpha: u8) -> Self {
        let mut card = self.clone();
        let by = |rect: Rect| Rect::new(rect.x + dx, rect.y + dy, rect.width, rect.height);
        card.area = by(card.area);
        card.content = by(card.content);
        card.reply = card.reply.map(by);
        card.progress = card.progress.map(by);
        card.timer = card.timer.map(by);
        card.alpha = alpha;

        card
    }
}

#[derive(Default, Clone)]
pub struct Stack {
    pub cards: Vec<Card>,
    pub targets: Vec<Target>,
    pub width: i32,
    pub height: i32,
}

impl Stack {
    /// Lay the cards out downward from the anchor edge, newest first.
    pub fn layout(
        config: &Config,
        history: &Notifications,
        text: &mut Text,
        output: (i32, i32),
        (reply, limit): (Option<u32>, usize),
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

        let total = history.toasts().count();

        for item in history.toasts().take(limit) {
            let top = if stack.height == 0 {
                0
            } else {
                stack.height + GAP
            };

            let reserved = if total > stack.cards.len() + 1 {
                MORE_HEIGHT + GAP
            } else {
                0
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
                (room - top - reserved - 2 * PAD - extra - app_height - title_height - 4).max(0)
                    / BODY.line();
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
            let timer = (config.progress_bar && item.deadline.is_some())
                .then(|| Rect::new(PAD, area.y + 1, width - 2 * PAD, 2));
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
                more: None,
                alpha: 255,
                timer,
            });
        }

        stack.collapse(total);
        stack
    }

    /// Add the "+N more" card when `total` popups exceed the shown cards.
    fn collapse(&mut self, total: usize) {
        if total <= self.cards.len() || self.cards.is_empty() {
            return;
        }

        let area = Rect::new(0, self.height + GAP, self.width, MORE_HEIGHT);
        self.height = area.bottom();
        self.targets.push(Target {
            card: MORE_ID,
            area,
            command: Command::More,
            label: None,
        });
        self.cards.push(Card {
            id: MORE_ID,
            area,
            content: area,
            title: vec![],
            body: vec![],
            reply: None,
            progress: None,
            more: Some(total - self.cards.len()),
            alpha: 255,
            timer: None,
        });
    }

    /// Cards with their layout rectangles, for the motion timelines.
    pub fn live(&self) -> Vec<(u32, Rect, Card)> {
        self.cards
            .iter()
            .map(|card| (card.id, card.area, card.clone()))
            .collect()
    }

    /// Apply animated poses; `bottom` mirrors distance-from-anchor to screen rows.
    pub fn placed(&self, poses: &[Pose<'_, Card>], height: i32, bottom: bool) -> Self {
        let mut stack = Self {
            width: self.width,
            height,
            ..Self::default()
        };

        let row = |pose: &Pose<'_, Card>| {
            if bottom {
                height - pose.area.y - pose.area.height
            } else {
                pose.area.y
            }
        };

        // Layout order first, so target indices stay stable; leaving cards last.
        let live = self
            .cards
            .iter()
            .filter_map(|card| poses.iter().find(|pose| pose.id == card.id));
        let leaving = poses.iter().filter(|pose| pose.leaving);

        for pose in live.chain(leaving) {
            let card = pose
                .payload
                .shifted(pose.dx, row(pose) - pose.payload.area.y, pose.alpha);

            for target in self.targets.iter().filter(|t| t.card == pose.id) {
                let mut target = target.clone();
                target.area = Rect::new(
                    target.area.x + pose.dx,
                    target.area.y + row(pose) - pose.payload.area.y,
                    target.area.width,
                    target.area.height,
                );
                stack.targets.push(target);
            }

            stack.cards.push(card);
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
                card: item.id,
                area,
                command,
                label: Some(label),
            });
        }

        if item.actions.iter().any(|action| action.key == "default") {
            let area = Rect::new(area.x, area.y, area.width, row.y - area.y);
            self.targets.push(Target {
                card: item.id,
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
}
