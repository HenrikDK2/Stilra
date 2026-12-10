use crate::{
    body::{BODY, paint_body},
    motion::fade_rect,
    toast::{APP, ART, Command, PAD, Stack, TITLE},
};

use std::time::{Duration, Instant};
use stilra_notifications::Notifications;
use stilra_ui::{
    IconKind, Rect, Scale, TextEdit,
    interact::{Focus, Interact},
    widgets::{Badge, Brush, Button, Kind, TextField, progress_bar},
};

impl Stack {
    /// Fade each translucent card over the physical pixels it covers.
    pub fn fade(&self, pixels: &mut [u32], stride: usize, scale: Scale) {
        for card in self.cards.iter().filter(|card| card.alpha < 255) {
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

    /// Filled part of every remaining-time bar at `now`, in logical pixels.
    pub fn timer_fills(&self, history: &Notifications, now: Instant) -> Vec<Rect> {
        self.cards
            .iter()
            .filter(|card| card.alpha == 255)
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
            brush
                .painter
                .fill(*fill, fill.height / 2, brush.theme.accent);
        }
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
            if let Some(count) = card.more {
                Badge::new(card.area, &format!("+{count} more"))
                    .style(APP)
                    .glass()
                    .radius(8)
                    .caption()
                    .paint(brush);
                continue;
            }

            let Some(item) = history.history().iter().find(|item| item.id == card.id) else {
                continue;
            };

            brush.popover(card.area, 8, false);

            if let Some(track) = card.timer {
                brush
                    .painter
                    .fill(track, track.height / 2, brush.theme.track);
            }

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

            if let Some(image) = item
                .image
                .as_ref()
                .filter(|_| card.content.x - card.area.x > PAD)
            {
                let area = Rect::new(card.area.x + PAD, card.content.y, ART, ART);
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

                if target.command == Command::Dismiss(target.card) {
                    Button::glyph(target.area, IconKind::Close, 1, 12).paint(brush, state);
                    continue;
                }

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
