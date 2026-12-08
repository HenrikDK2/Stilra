//! Notification entry cards in the notification history: image, application name, bold
//! summary, full body, action buttons and the Mark read button.

use super::{Content, IconKind, Painter, Rect, Row, State};
use crate::details::Kind;
use crate::details::notices::{BODY, HEAD, TEXT, TEXT_END};
use stilra_ui::text::Style;
use stilra_ui::widgets::{Button, Kind as ButtonKind};

const IMAGE: i32 = 40;
const IMAGE_INSET: i32 = 12;
const SUMMARY: Style = Style::new(13, 600);
const APP: Style = Style::new(11, 500);
/// Glyph cache slots for Mark read buttons and image fallbacks.
const CLOSE_SLOT: usize = 330;
const BELL_SLOT: usize = 360;

impl Painter<'_> {
    /// One part of a notification entry. `tint` is the pointer feedback for buttons.
    pub(super) fn notice_row(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        (tint, focused): (f32, bool),
    ) {
        let theme = &content.config.theme;
        let state = State {
            focus: focused,
            ..State::default()
        };

        match row.kind {
            Kind::Notice { id, .. } => {
                self.round(rect, 10, theme.card, 0);
                let image = Rect::new(rect.x + IMAGE_INSET, rect.y + 14, IMAGE, IMAGE);
                let entry = content
                    .services
                    .media
                    .notifications()
                    .history()
                    .iter()
                    .find(|entry| entry.id == id);

                match entry.and_then(|entry| entry.image.as_ref()) {
                    Some(picture) => picture.paint(|size, pixels| {
                        self.brush(&mut content.text, theme)
                            .painter
                            .image_fit(image, 8, size, pixels);
                    }),
                    None => {
                        self.round(image, 8, theme.off, 0);
                        self.icon(
                            BELL_SLOT + index % 24,
                            IconKind::Bell,
                            image,
                            18,
                            theme.text2,
                        );
                    }
                }

                let column = |y: i32, height: i32| {
                    Rect::new(
                        rect.x + TEXT,
                        rect.y + y,
                        rect.width - TEXT - TEXT_END - 28,
                        height,
                    )
                };

                let mut brush = self.brush(&mut content.text, theme);
                brush.label_left(&row.note, APP, column(14, 18), theme.text3);
                brush.label_left(&row.label, SUMMARY, column(34, HEAD - 34), theme.text1);
            }
            Kind::Line => {
                self.brush(&mut content.text, theme).label_left(
                    &row.label,
                    BODY,
                    rect,
                    theme.text3,
                );
            }
            Kind::Close => {
                Button::glyph(rect, IconKind::Close, CLOSE_SLOT + index % 24, 12)
                    .pointer_tint(tint)
                    .paint(&mut self.brush(&mut content.text, theme), state);
            }
            Kind::Button { .. } => {
                Button::new(rect, &row.label)
                    .kind(ButtonKind::Plain)
                    .fill(theme.card)
                    .radius(8)
                    .pointer_tint(tint)
                    .paint(&mut self.brush(&mut content.text, theme), state);
            }
            _ => {}
        }
    }
}
