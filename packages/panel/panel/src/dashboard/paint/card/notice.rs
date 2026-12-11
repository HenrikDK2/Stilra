//! Notification entry cards in the notification history: image, application name, bold
//! summary, full body, action buttons and the Mark read button. The card itself is the
//! shared `NotificationCard`; this maps history rows onto it.

use super::{Content, Painter, Rect, Row, State};
use crate::details::Kind;
use crate::details::notices::{BODY, HEAD, INSET, TEXT, TEXT_END, app_icon_resolves};
use stilra_raster::IconKind;
use stilra_ui::widgets::{NoticeAction, NoticeArt, NotificationCard, paint_action};

const IMAGE: i32 = 40;
const IMAGE_INSET: i32 = 12;
/// Top of the text column inside an entry card.
const TEXT_TOP: i32 = 12;
/// Room kept free for the Mark read button at the card's top right.
const CLOSE_ROOM: i32 = 28;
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

        let mut brush = self.brush(&mut content.text, theme);

        match row.kind {
            Kind::Notice { id, .. } => {
                let entry = content
                    .services
                    .media
                    .notifications()
                    .history()
                    .iter()
                    .find(|entry| entry.id == id);
                let image = entry.and_then(|entry| entry.image.as_ref());
                let has_app_icon = !row.note.is_empty() && app_icon_resolves(&row.note);

                let mut card = if let Some(image) = image {
                    let paint_image = |brush: &mut stilra_ui::Brush, area: Rect, radius: i32| {
                        if let Some(image) = image {
                            image.paint(|size, pixels| {
                                brush.painter.image_fit(area, radius, size, pixels);
                            });
                        }
                    };
                    let slot = Rect::new(rect.x + IMAGE_INSET, rect.y + 14, IMAGE, IMAGE);
                    let column = Rect::new(
                        rect.x + TEXT,
                        rect.y + TEXT_TOP,
                        rect.width - TEXT - TEXT_END - CLOSE_ROOM,
                        HEAD - TEXT_TOP,
                    );
                    NotificationCard::new(rect, column).art(slot, NoticeArt::Image(&paint_image))
                } else if has_app_icon {
                    let app_id = row.note.to_string();
                    let paint_app_icon =
                        move |brush: &mut stilra_ui::Brush, area: Rect, radius: i32| {
                            brush.painter.fill(area, radius, brush.theme.off);
                            if !brush
                                .painter
                                .app_icon(&mut content.icons, &app_id, area, 24)
                            {
                                brush.painter.glyph(
                                    BELL_SLOT + index % 24,
                                    IconKind::Bell,
                                    area,
                                    18,
                                    brush.theme.text2,
                                );
                            }
                        };
                    let slot = Rect::new(rect.x + IMAGE_INSET, rect.y + 14, IMAGE, IMAGE);
                    let column = Rect::new(
                        rect.x + TEXT,
                        rect.y + TEXT_TOP,
                        rect.width - TEXT - TEXT_END - CLOSE_ROOM,
                        HEAD - TEXT_TOP,
                    );
                    NotificationCard::new(rect, column)
                        .art(slot, NoticeArt::AppIcon(&paint_app_icon))
                } else {
                    let column = Rect::new(
                        rect.x + INSET,
                        rect.y + TEXT_TOP,
                        rect.width - INSET - TEXT_END - CLOSE_ROOM,
                        HEAD - TEXT_TOP,
                    );
                    NotificationCard::new(rect, column)
                        .inline_glyph(BELL_SLOT + index % 24, IconKind::Bell)
                };

                card.app(&row.note)
                    .title(std::slice::from_ref(&row.label))
                    .paint(&mut brush);
            }
            Kind::Line => {
                let ink = theme.text2;
                brush.label_left(&row.label, BODY, rect, ink);
            }
            Kind::Close => paint_action(
                &mut brush,
                rect,
                &row.label,
                NoticeAction::Dismiss(CLOSE_SLOT + index % 24),
                (state, tint),
            ),
            Kind::Button { .. } => paint_action(
                &mut brush,
                rect,
                &row.label,
                NoticeAction::Choice,
                (state, tint),
            ),
            _ => {}
        }
    }
}
