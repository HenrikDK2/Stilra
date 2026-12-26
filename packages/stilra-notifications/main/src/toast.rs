use crate::{
    body::{BODY, body_lines},
    config::Config,
    motion::Pose,
};

use stilra_notifications::{Notification, Notifications};
use stilra_ui::{Rect, Text};

pub use stilra_ui::widgets::{NOTICE_APP as APP, NOTICE_TITLE as TITLE};

pub const PAD: i32 = 12;
pub const GAP: i32 = 8;
pub const ART: i32 = 48;
pub const MORE_HEIGHT: i32 = 32;
/// Square close affordance in the card's top-right corner.
pub const CLOSE: i32 = 24;
const ROW: i32 = 32;
/// Card id of the collapsed "+N more" card.
pub const MORE_ID: u32 = u32::MAX;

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

#[derive(Clone, PartialEq)]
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
    pub fn shifted(&self, dx: i32, dy: i32, alpha: u8) -> Self {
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
            let more = total > stack.cards.len() + 1;
            let reserved = if more { MORE_HEIGHT + GAP } else { 0 };
            let is_reply = reply == Some(item.id) && Self::allows_reply(item);

            if !stack.add(item, text, (room, reserved), is_reply, config.progress_bar) {
                break;
            }
        }

        if stack.height + MORE_HEIGHT + GAP <= room {
            stack.collapse(total);
        }
        stack
    }

    /// Adds a card below the others; its body leaves `reserved` rows free. False without room.
    fn add(
        &mut self,
        item: &Notification,
        text: &mut Text,
        (room, reserved): (i32, i32),
        is_reply: bool,
        progress_bar: bool,
    ) -> bool {
        let width = self.width;
        let top = if self.height == 0 {
            0
        } else {
            self.height + GAP
        };
        let inset = if item.image.is_some() && width >= 176 {
            ART + PAD
        } else {
            0
        };
        let content = Rect::new(PAD + inset, top + PAD, width - 2 * PAD - inset, 0);
        let choices = Self::choices(item, is_reply, width - 2 * PAD);
        let row_height = if choices.is_empty() { 0 } else { ROW };

        let app_height = if item.app.is_empty() {
            0
        } else {
            APP.line() + 2
        };
        let title = text
            .wrap(&item.summary, TITLE, content.width - CLOSE, 2)
            .to_vec();
        let title_height = TITLE.line() * title.len() as i32;
        // Each extra row owns the gap above it, including an inline reply.
        let reply_height = if is_reply { ROW + GAP } else { 0 };
        let progress_height = if item.progress.is_some() {
            APP.line() + GAP
        } else {
            0
        };
        let extra = reply_height + progress_height + if choices.is_empty() { 0 } else { ROW + GAP };
        let available = (room - top - reserved - 2 * PAD - extra - app_height - title_height - 4)
            .max(0)
            / BODY.line();
        let body = body_lines(item, text, content.width, available);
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

        if area.bottom() > room || (!self.cards.is_empty() && area.bottom() + reserved > room) {
            return false;
        }

        let row = Rect::new(
            PAD,
            area.bottom() - PAD - row_height,
            width - 2 * PAD,
            row_height,
        );
        let mut top = area.bottom() - PAD - extra;
        let progress = item.progress.map(|_| {
            let line = Rect::new(PAD, top + GAP, row.width - 44, APP.line());
            top += progress_height;
            line.place(line.width, 4, 0., 0.5)
        });
        let reply = is_reply.then(|| Rect::new(PAD, top + GAP, row.width, ROW));
        let timer = (progress_bar && item.deadline.is_some())
            .then(|| Rect::new(PAD, area.y + 1, width - 2 * PAD, 2));
        self.actions(item, area, row, choices);
        self.height = area.bottom();
        self.cards.push(Card {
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

        true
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
            // perf-ok: small bounded `poses`; linear scan beats building an index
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
                // Keep indices stable for presses and keyboard focus during the push delay.
                if pose.alpha == 0 {
                    target.area.width = 0;
                }

                stack.targets.push(target);
            }

            stack.cards.push(card);
        }

        stack
    }

    pub fn over_card(&self, (x, y): (f64, f64)) -> bool {
        self.cards
            .iter()
            .any(|card| card.alpha > 0 && card.area.contains(x.floor() as i32, y.floor() as i32))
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
