use crate::{
    body::spans,
    motion::fade_rect,
    toast::{ART, CLOSE, Card, Command, PAD, Stack},
};

use std::time::{Duration, Instant};
use stilra_notifications::Notifications;
use stilra_ui::{
    Rect, Scale,
    interact::{Focus, Interact},
    widgets::{
        Brush, NoticeAction, NoticeArt, NoticeBody, NotificationCard, more_card, paint_action,
        timer_fill,
    },
};

impl Stack {
    /// Fade each translucent card over the physical pixels it covers.
    pub fn fade(&self, pixels: &mut [u32], stride: usize, scale: Scale) {
        for card in self
            .cards
            .iter()
            .filter(|card| card.alpha > 0 && card.alpha < 255)
        {
            let area = card.area.scaled(scale);
            fade_rect(
                pixels,
                stride,
                (area.x, area.y, area.width, area.height),
                card.alpha,
            );
        }
    }

    /// Remaining-time bar areas of opaque cards; painted by [`Self::paint_timers`].
    pub fn timers(&self) -> impl Iterator<Item = Rect> + '_ {
        self.cards
            .iter()
            .filter(|card| card.alpha == 255)
            .filter_map(|card| card.timer)
    }

    /// Filled part of every opaque card's remaining-time bar at `now`, in logical pixels.
    pub fn timer_fills(&self, history: &Notifications, now: Instant) -> Vec<Rect> {
        self.fills(history, now, |card| card.alpha == 255)
    }

    /// Bar fills of cards still fading; painted under the fade so they fade with the card.
    pub fn fading_fills(&self, history: &Notifications, now: Instant) -> Vec<Rect> {
        self.fills(history, now, |card| card.alpha > 0 && card.alpha < 255)
    }

    fn fills(
        &self,
        history: &Notifications,
        now: Instant,
        pick: impl Fn(&crate::toast::Card) -> bool,
    ) -> Vec<Rect> {
        self.cards
            .iter()
            .filter(|card| pick(card))
            .filter_map(|card| {
                let item = history.history().iter().find(|item| item.id == card.id)?;
                let (area, left) = card.timer.zip(history.time_left(item, now))?;
                let width = (area.width as f32 * left).round() as i32;

                Some(Rect::new(area.x, area.y, width, area.height))
            })
            .collect()
    }

    /// Time until some bar's fill next changes width by a whole logical pixel; `None` once
    /// every bar is empty (expiry follows) or no bar counts.
    pub fn next_fill_change(&self, history: &Notifications, now: Instant) -> Option<Duration> {
        self.cards
            .iter()
            .filter(|card| card.alpha == 255)
            .filter_map(|card| {
                let item = history.history().iter().find(|item| item.id == card.id)?;
                let (area, left) = card.timer.zip(history.time_left(item, now))?;
                let width = area.width as f32;
                let fill = (width * left).round();

                if fill < 1.0 {
                    return None;
                }

                // The fill drops to `fill - 1` when the remainder falls below this.
                let remainder = (fill - 0.5) / width * item.lifetime.as_secs_f32();
                let at = item
                    .deadline?
                    .checked_sub(Duration::from_secs_f32(remainder))
                    .unwrap_or(now);

                Some(at.saturating_duration_since(now))
            })
            .min()
    }

    /// Paint bar `fills` from [`Self::timer_fills`] over cards painted by [`Self::paint`].
    pub fn paint_timers(brush: &mut Brush, fills: &[Rect]) {
        for fill in fills {
            timer_fill(brush, *fill);
        }
    }

    /// Paint the cards, and the actions on them, whose fade state is `fading`. Fading cards
    /// are painted and faded first so an opaque neighbour is never dimmed or wiped by them.
    pub fn paint(
        &self,
        brush: &mut Brush,
        history: &Notifications,
        (pointer, feedback): (&Interact, &crate::motion::ActionTint),
        (focus, reply): (&Focus, &crate::reply::Reply),
        picked: impl Fn(&Card) -> bool,
    ) {
        for card in self.cards.iter().filter(|card| picked(card)) {
            Self::paint_card(brush, card, history, reply);
        }

        self.paint_actions(brush, (pointer, feedback), focus, &picked);
    }

    /// One card without its actions.
    pub fn paint_card(
        brush: &mut Brush,
        card: &Card,
        history: &Notifications,
        reply: &crate::reply::Reply,
    ) {
        if let Some(count) = card.more {
            return more_card(brush, card.area, count);
        }

        let Some(item) = history.history().iter().find(|item| item.id == card.id) else {
            return;
        };

        let spans = spans(item);
        let image = item
            .image
            .as_ref()
            .filter(|_| card.content.x - card.area.x > PAD);
        let paint_image = |brush: &mut Brush, area: Rect, radius: i32| {
            if let Some(image) = image {
                image.paint(|size, pixels| brush.painter.image_fit(area, radius, size, pixels));
            }
        };

        let mut view = NotificationCard::new(card.area, card.content)
            .dismiss_space(CLOSE)
            .app(&item.app)
            .title(&card.title)
            .body(NoticeBody {
                text: &item.body,
                spans: &spans,
                lines: &card.body,
            });
        if let Some(track) = card.timer {
            view = view.timer(track);
        }

        if image.is_some() {
            let area = Rect::new(card.area.x + PAD, card.content.y, ART, ART);
            view = view.art(area, NoticeArt::Image(&paint_image));
        }

        if let Some((area, value)) = card.progress.zip(item.progress) {
            view = view.progress(area, value);
        }

        if let Some(area) = card.reply
            && reply.id() == Some(card.id)
        {
            view = view.reply_with_focus(area, reply.field(), reply.focused());
        }

        view.paint(brush);
    }

    /// Labelled actions on the cards `picked` accepts.
    pub fn paint_actions(
        &self,
        brush: &mut Brush,
        (pointer, feedback): (&Interact, &crate::motion::ActionTint),
        focus: &Focus,
        picked: impl Fn(&Card) -> bool,
    ) {
        for (index, target) in self.targets.iter().enumerate() {
            if target.command == Command::More
                && focus.current() == Some(index)
                && self
                    .cards
                    .iter()
                    .any(|card| card.id == target.card && picked(card))
            {
                brush.focus_ring(target.area.inset(4), 8);
            }

            let Some(label) = &target.label else {
                continue;
            };

            let card = self.cards.iter().find(|card| card.id == target.card);
            if card.is_none_or(|card| !picked(card)) {
                continue;
            }

            let mut state = pointer.state(index);
            state.focus = focus.current() == Some(index);

            let tint = feedback.amount((target.card, index));

            let action = if target.command == Command::Dismiss(target.card) {
                NoticeAction::Dismiss(1)
            } else {
                NoticeAction::Choice
            };
            paint_action(brush, target.area, label, action, (state, tint));
        }
    }
}
