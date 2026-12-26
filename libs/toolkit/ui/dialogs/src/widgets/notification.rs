//! The notification card: popup toasts and the panel's history entries share this look.

use super::{Badge, Brush, Button, Kind, TextField, progress_bar};
use crate::text::{
    Style,
    spans::{Span, any_bold, pieces},
};

use crate::{IconKind, Rect, Text, TextEdit, interact::State};

pub const TITLE: Style = Style::new(15, 400);
pub const APP: Style = Style::new(12, 400);
pub const BODY: Style = Style::new(14, 400);
/// Corner radius of the card and of its buttons.
pub const RADIUS: i32 = 8;
/// Corner radius of the picture.
const ART_RADIUS: i32 = 6;
/// Subtle inline glyph size and gap beside the app name when no art tile is shown.
const INLINE_GLYPH: i32 = 12;
const INLINE_GLYPH_GAP: i32 = 4;

/// What fills the picture slot.
pub enum Art<'a> {
    /// Painted by the caller into the slot with the corner radius it gets.
    Image(&'a dyn Fn(&mut Brush, Rect, i32)),
    /// App icon painted into the slot.
    AppIcon(&'a mut dyn FnMut(&mut Brush, Rect, i32)),
}

/// A notification card; every part is optional so toasts and history entries share it.
///
/// ```ignore
/// NotificationCard::new(area, content)
///     .app("Mail")
///     .title(&lines)
///     .timer(track)
///     .paint(brush);
/// ```
pub struct NotificationCard<'a> {
    area: Rect,
    content: Rect,
    heading_width: i32,
    app: &'a str,
    title: &'a [String],
    body: Option<Body<'a>>,
    art: Option<(Rect, Art<'a>)>,
    inline_glyph: Option<(usize, IconKind)>,
    timer: Option<Rect>,
    progress: Option<(Rect, u8)>,
    reply: Option<(Rect, &'a TextEdit, bool)>,
    surface: bool,
}

/// Wrapped body lines of one notification with their markup.
#[derive(Clone, Copy)]
pub struct Body<'a> {
    pub text: &'a str,
    pub spans: &'a [Span],
    pub lines: &'a [String],
}

impl<'a> NotificationCard<'a> {
    /// A card over `area` whose text column is `content` (top-left of the first line).
    pub fn new(area: Rect, content: Rect) -> Self {
        Self {
            area,
            content,
            heading_width: content.width,
            app: "",
            title: &[],
            body: None,
            art: None,
            inline_glyph: None,
            timer: None,
            progress: None,
            reply: None,
            surface: true,
        }
    }

    /// Reserve room for the close action beside the sender and title only.
    pub fn dismiss_space(mut self, width: i32) -> Self {
        self.heading_width = (self.content.width - width.max(0)).max(0);
        self
    }

    pub fn app(mut self, app: &'a str) -> Self {
        // The default sender names the delivery tool, not the originating app.
        // Keep the protocol identity intact for matching and icon lookup.
        self.app = match app {
            "notify-send" => "Notification",
            _ => app,
        };
        self
    }

    pub fn title(mut self, lines: &'a [String]) -> Self {
        self.title = lines;
        self
    }

    pub fn body(mut self, body: Body<'a>) -> Self {
        self.body = Some(body);
        self
    }

    pub fn art(mut self, slot: Rect, art: Art<'a>) -> Self {
        self.art = Some((slot, art));
        self
    }

    pub fn inline_glyph(mut self, slot: usize, kind: IconKind) -> Self {
        self.inline_glyph = Some((slot, kind));
        self
    }

    /// Track of the remaining-time bar (toasts); the fill is [`timer_fill`].
    pub fn timer(mut self, track: Rect) -> Self {
        self.timer = Some(track);
        self
    }

    pub fn progress(mut self, area: Rect, percent: u8) -> Self {
        self.progress = Some((area, percent));
        self
    }

    pub fn reply(self, area: Rect, edit: &'a TextEdit) -> Self {
        self.reply_with_focus(area, edit, true)
    }

    /// Keep a draft visible while keyboard focus moves to another control.
    pub fn reply_with_focus(mut self, area: Rect, edit: &'a TextEdit, focused: bool) -> Self {
        self.reply = Some((area, edit, focused));
        self
    }

    /// Skip the card surface; the caller already painted it.
    pub fn bare(mut self) -> Self {
        self.surface = false;
        self
    }

    pub fn paint(self, brush: &mut Brush) {
        if self.surface {
            brush.popover(self.area, RADIUS, false);
        }

        if let Some(track) = self.timer {
            brush
                .painter
                .fill(track, track.height / 2, brush.theme.track);
        }

        let (x, width) = (self.content.x, self.content.width);
        let mut top = self.content.y;

        if !self.app.is_empty() {
            let mut app_x = x;

            if let Some((slot, kind)) = self.inline_glyph {
                let glyph_rect = Rect::new(x, top, INLINE_GLYPH, APP.line());
                brush
                    .painter
                    .glyph(slot, kind, glyph_rect, INLINE_GLYPH, brush.theme.text3);
                app_x += INLINE_GLYPH + INLINE_GLYPH_GAP;
            }

            let area = Rect::new(
                app_x,
                top,
                (self.heading_width - (app_x - x)).max(0),
                APP.line(),
            );
            brush.label_left(self.app, APP, area, brush.theme.text2);
            top += APP.line() + 2;
        }

        for line in self.title {
            let area = Rect::new(x, top, self.heading_width, TITLE.line());
            brush.label_left(line, TITLE, area, brush.theme.text1);
            top += TITLE.line();
        }

        if let Some(body) = self.body {
            top += 4;
            let mut offset = 0;

            for line in body.lines {
                let area = Rect::new(x, top, width, BODY.line());
                paint_body_line(brush, body, line, area, &mut offset);
                top += BODY.line();
            }
        }

        if let Some((slot, art)) = self.art {
            match art {
                Art::Image(paint) => paint(brush, slot, ART_RADIUS),
                Art::AppIcon(paint) => paint(brush, slot, ART_RADIUS),
            }
        }

        if let Some((area, percent)) = self.progress {
            progress_bar(brush, area, f64::from(percent) / 100.);
            let label = Rect::new(
                area.right() + 4,
                area.center().1 - APP.line() / 2,
                40,
                APP.line(),
            );
            brush.label_right(&format!("{percent}%"), APP, label, brush.theme.text2);
        }

        if let Some((area, edit, focused)) = self.reply {
            TextField::new(area)
                .placeholder("Reply")
                .paint(brush, edit, focused);
        }
    }
}

#[cfg(test)]
mod tests;

/// Filled part of a remaining-time bar.
pub fn timer_fill(brush: &mut Brush, fill: Rect) {
    brush
        .painter
        .fill(fill, fill.height / 2, brush.theme.accent);
}

/// The collapsed "+N more" card.
pub fn more_card(brush: &mut Brush, area: Rect, count: usize) {
    Badge::new(area, &format!("+{count} more"))
        .style(APP)
        .glass()
        .radius(RADIUS)
        .caption()
        .paint(brush);
}

/// Button role on a notification card.
#[derive(Clone, Copy)]
pub enum Action {
    /// Close glyph (glyph cache slot): dismiss the toast, mark a history entry read.
    Dismiss(usize),
    /// Labelled action button.
    Choice,
}

/// Paint an action or dismiss button; `tint` is the pointer feedback (0 none, 1 pressed).
pub fn paint_action(
    brush: &mut Brush,
    area: Rect,
    label: &str,
    action: Action,
    (state, tint): (State, f32),
) {
    match action {
        Action::Dismiss(slot) => {
            Button::glyph(area, IconKind::Close, slot, 12)
                .pointer_tint(tint)
                .paint(brush, state);
        }
        Action::Choice => {
            let fill = brush.theme.card;
            Button::new(area, label)
                .kind(Kind::Plain)
                .fill(fill)
                .radius(RADIUS)
                .pointer_tint(tint)
                .paint(brush, state);
        }
    }
}

/// Wrap a body for at most `available` (capped at 4) lines.
pub fn wrap_body(
    text: &mut Text,
    body: &str,
    spans: &[Span],
    width: i32,
    available: i32,
) -> Vec<String> {
    if available <= 0 || body.is_empty() {
        return vec![];
    }

    let style = if any_bold(spans) {
        BODY.with_weight(600)
    } else {
        BODY
    };

    text.wrap(body, style, width, available.min(4) as usize)
        .to_vec()
}

/// Paint one wrapped body `line`, continuing from byte `offset` of the body (advanced past it).
/// Falls back to plain text when the line is not found or the body has no markup.
pub fn paint_body_line(brush: &mut Brush, body: Body, line: &str, area: Rect, offset: &mut usize) {
    let ink = brush.theme.text2;
    let prefix = line.trim_end_matches('…');
    let found = body
        .text
        .get(*offset..)
        .and_then(|rest| rest.find(prefix))
        .map(|start| start + *offset);
    let Some(start) = found.filter(|_| !body.spans.is_empty()) else {
        if let Some(start) = found {
            *offset = start + prefix.len();
        }

        brush.label_left(line, BODY, area, ink);
        return;
    };

    let end = start + prefix.len();
    *offset = end;

    let mut x = area.x;
    let clip = brush.painter.clip();
    brush.painter.set_clip(clip.intersection(area));

    let ellipsis = &line[prefix.len()..];

    for piece in pieces(body.text, body.spans, start..end)
        .into_iter()
        .map(|piece| (piece.text, piece.bold, piece.underline))
        .chain((!ellipsis.is_empty()).then_some((ellipsis, false, false)))
    {
        let (copy, bold, underline) = piece;
        let style = if bold { BODY.with_weight(600) } else { BODY };
        let width = brush.text.measure(copy, style).min(area.right() - x).max(0);

        if width == 0 {
            continue;
        }

        brush.label_at(copy, style, x, area.y, ink);

        if underline {
            brush
                .painter
                .line(Rect::new(x, area.bottom() - 3, width, 1), ink);
        }

        x += width;
    }

    brush.painter.set_clip(clip);
}
