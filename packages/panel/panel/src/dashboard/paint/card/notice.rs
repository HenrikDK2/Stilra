//! Notification entry cards in the notification history: image, application name, the
//! summary, full body, action buttons and the Mark read button. The card itself is the
//! shared `NotificationCard`; this maps history rows onto it.

use super::{CardHit, CardView, Content, Options, Painter, Rect, Row, State};
use crate::details::Kind;
use crate::details::notices::{APP_ICON_SIZE, BODY, HEAD, INSET, TEXT, TEXT_END};
use stilra_raster::IconKind;
use stilra_ui::widgets::{NoticeAction, NoticeArt, NotificationCard, paint_action};

const IMAGE: i32 = 40;
const IMAGE_INSET: i32 = 12;
/// Top of the text column inside an entry card.
const TEXT_TOP: i32 = 12;
/// Room kept free for the Mark read button at the card's top right.
const CLOSE_ROOM: i32 = 28;
/// Glyph cache slots for Mark read buttons and inline bell glyphs.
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
        if let Kind::Notice { id, has_art, .. } = row.kind {
            self.paint_notice(content, (index, rect), row, id, has_art);
            return;
        }

        let theme = &content.config.theme;
        let state = State {
            focus: focused,
            ..State::default()
        };

        let mut brush = self.brush(&mut content.text, theme);

        match row.kind {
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
            Kind::Button { .. } | Kind::Item => paint_action(
                &mut brush,
                rect,
                &row.label,
                NoticeAction::Choice,
                (state, tint),
            ),
            _ => {}
        }
    }

    pub(super) fn notice_footer(
        &mut self,
        content: &mut Content,
        view: CardView,
        options: &Options,
    ) {
        if let Some(button) = view.card.clear_all() {
            let index = options.rows.len() - 1;
            self.notice_row(
                content,
                (index, button),
                &options.rows[index],
                (
                    view.tint(CardHit::Row(index)),
                    options.focus == crate::details::CardFocus::Row && index == options.selected,
                ),
            );
        }
    }

    fn paint_notice(
        &mut self,
        content: &mut Content,
        (index, rect): (usize, Rect),
        row: &Row,
        id: u32,
        has_art: bool,
    ) {
        let theme = &content.config.theme;
        let mut brush = self.brush(&mut content.text, theme);
        let entry = content
            .services
            .media
            .notifications()
            .history()
            .iter()
            .find(|entry| entry.id == id);
        let image = entry.and_then(|entry| entry.image.as_ref());
        let icons = &mut content.icons;

        let text_x = if has_art { TEXT } else { INSET };
        let column = Rect::new(
            rect.x + text_x,
            rect.y + TEXT_TOP,
            rect.width - text_x - TEXT_END,
            HEAD - TEXT_TOP,
        );
        let slot = Rect::new(rect.x + IMAGE_INSET, rect.y + 14, IMAGE, IMAGE);
        let card = NotificationCard::new(rect, column)
            .dismiss_space(CLOSE_ROOM)
            .app(&row.note)
            .title(std::slice::from_ref(&row.label));

        if let Some(image) = image {
            let paint_image = |brush: &mut stilra_ui::Brush, area: Rect, radius: i32| {
                image.paint(|size, pixels| brush.painter.image_fit(area, radius, size, pixels));
            };

            card.art(slot, NoticeArt::Image(&paint_image))
                .paint(&mut brush);
        } else if has_art && !row.note.is_empty() {
            let mut paint_app_icon = |brush: &mut stilra_ui::Brush, area: Rect, _radius: i32| {
                let _ = brush
                    .painter
                    .app_icon(icons, &row.note, area, APP_ICON_SIZE);
            };

            card.art(slot, NoticeArt::AppIcon(&mut paint_app_icon))
                .paint(&mut brush);
        } else {
            card.inline_glyph(BELL_SLOT + index % 24, IconKind::Bell)
                .paint(&mut brush);
        }
    }
}
