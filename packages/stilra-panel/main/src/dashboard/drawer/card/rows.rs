//! List geometry and the visible window of a detail card.

use super::{Card, ENTRY, ServiceCard, notices, trust};
use crate::dashboard::details::notices::{ACTIONS, GAP, HEAD, INSET, LINE, TEXT, TEXT_END};
use crate::dashboard::details::{Kind, Options};
use crate::dashboard::popup::Control;
use stilra_ui::Rect;

const ROW: i32 = ServiceCard::ROW;
const SECTION: i32 = 20;
const LEVEL: i32 = 40;
const INPUT_SECTION: i32 = 24;
/// Tallest list part; longer lists scroll with the selection.
const LIST_MAX: i32 = 6 * ROW;
/// Notification entries are taller than list rows; show about three of them.
const NOTICES_MAX: i32 = 12 * ROW;
/// Mark read button size and its inset from the entry card's top right corner.
const CLOSE: i32 = 28;
const CLOSE_INSET: i32 = 8;
const BUTTON_HEIGHT: i32 = 30;

/// Rectangle of one part of a notification entry; `y` is the top of its slot. The entry
/// card spans the same insets as the header row, so its right edge meets the switch's.
fn notice_rect(card: Rect, kind: Kind, y: i32, has_art: bool) -> Option<Rect> {
    let left = card.x + INSET;
    let width = card.width - 2 * INSET;
    let text_x = if has_art { TEXT } else { INSET };

    Some(match kind {
        Kind::Notice { height, .. } => Rect::new(left, y, width, i32::from(height)),
        Kind::Line => Rect::new(left + text_x, y, width - text_x - TEXT_END, LINE),
        Kind::Close => Rect::new(
            left + width - CLOSE_INSET - CLOSE,
            y - HEAD + CLOSE_INSET,
            CLOSE,
            CLOSE,
        ),
        Kind::Button { x, width, first } => Rect::new(
            left + text_x + i32::from(x),
            if first { y } else { y - ACTIONS } + (ACTIONS - BUTTON_HEIGHT) / 2,
            i32::from(width),
            BUTTON_HEIGHT,
        ),
        Kind::Gap => Rect::new(left, y, width, 0),
        _ => return None,
    })
}

/// Room for both headings, four outputs and the first input.
const DEVICES_LIST_MAX: i32 = SECTION + INPUT_SECTION + 5 * ROW;

pub(super) fn list_len(options: &Options) -> usize {
    options.rows.len() - usize::from(notices::has_clear_all(options))
}

pub(super) fn row_height(options: &Options, index: usize) -> i32 {
    let row = &options.rows[index];

    if options.control == Some(Control::Volume) {
        return match row.kind {
            Kind::Section if index == 0 => SECTION,
            Kind::Section => INPUT_SECTION,
            _ if options.applications() => LEVEL,
            _ => ROW,
        };
    }

    if trust(row) {
        return 0;
    }

    if options.control == Some(Control::Ethernet) {
        return 30;
    }

    match row.kind {
        Kind::Item | Kind::Text | Kind::Property => ROW,
        Kind::Section => SECTION,
        Kind::Level(..) => LEVEL,
        Kind::Notice { .. } => HEAD,
        Kind::Line => LINE,
        Kind::Button { first: true, .. } => ACTIONS,
        Kind::Close | Kind::Button { .. } => 0,
        Kind::Gap => GAP,
    }
}

/// Scroll position of an overflowing list: bar track, pixels above the window and pixels
/// below it, or `None` when every row shows.
pub struct Overflow {
    pub track: Rect,
    pub above: i32,
    pub below: i32,
}

impl Card {
    pub fn overflow(&self, options: &Options) -> Option<Overflow> {
        let viewport = self.list_viewport();
        let (above, below) = if self.control == Some(Control::Notifications) {
            options.history.overflow(viewport.height)?
        } else {
            if self.end - self.first >= list_len(options) {
                return None;
            }
            let tops = row_tops(options);
            let total = tops
                .last()
                .map_or(0, |top| top + row_height(options, tops.len() - 1));
            let end = tops.get(self.end).copied().unwrap_or(total);
            (tops[self.first], total - end)
        };
        let top = viewport.y + 4;

        Some(Overflow {
            track: Rect::new(
                self.rect.right() - 7,
                top,
                3,
                (viewport.bottom() - 4 - top).max(0),
            ),
            above,
            below,
        })
    }
}

/// Top of every row within the list, from the first row.
pub fn row_tops(options: &Options) -> Vec<i32> {
    let mut y = 0;

    (0..list_len(options))
        .map(|index| {
            let top = y;
            y += row_height(options, index);
            top
        })
        .collect()
}

impl Card {
    /// Visible rows and their rectangles, top to bottom.
    pub fn rows<'a>(&self, options: &'a Options) -> impl Iterator<Item = (usize, Rect)> + 'a {
        let card = *self;
        let list = self.list_viewport();
        let mut y = list.y + self.shift;
        let mut has_art = false;
        // A body can be taller than the viewport. Keep its clipped card surface
        // behind the remaining lines, without replaying its offscreen controls.
        let mut head = card.first;
        let mut top = y;
        while head > 0
            && matches!(
                options.rows[head].kind,
                Kind::Close | Kind::Line | Kind::Button { .. } | Kind::Gap
            )
        {
            head -= 1;
            top -= row_height(options, head);
        }
        let continuation = if head < card.first {
            let kind = options.rows[head].kind;
            has_art = matches!(kind, Kind::Notice { has_art: true, .. });
            notice_rect(card.rect, kind, top, has_art)
                .map(|rect| (head, rect.offset(options.history.presence.shift(head), 0)))
        } else {
            None
        };

        let rows = (card.first..card.end).map(move |index| {
            if let Kind::Notice { has_art: art, .. } = options.rows[index].kind {
                has_art = art;
            }

            let height = row_height(options, index);
            let mut rect = card.inset(y, height);

            if card.control == Some(Control::Volume) {
                if card.standalone {
                    rect.x += 12;
                    rect.width -= 24;
                }

                if !matches!(options.rows[index].kind, Kind::Section) {
                    rect.height = 32;
                }
            } else if trust(&options.rows[index]) {
                rect = Rect::new(rect.right() - 70, y - ROW, 62, ROW - 4);
            } else if let Some(notice) =
                notice_rect(card.rect, options.rows[index].kind, y, has_art)
            {
                rect = notice;
            } else {
                rect = ServiceCard::row(list, y, height);

                if card.control != Some(Control::Wifi) {
                    rect.height = (rect.height - 4).max(0);
                }
            }

            y += height;

            if card.entry && index == options.selected {
                y += ENTRY;
            }

            rect.y += options.slide.offset(index);
            rect.x += options.history.presence.shift(index);

            (index, rect)
        });
        continuation.into_iter().chain(rows)
    }
}

/// Tallest list part of the card shown for `options`.
pub(super) fn list_limit(options: &Options) -> i32 {
    if options.control == Some(Control::Volume) {
        DEVICES_LIST_MAX
    } else if options.control == Some(Control::Notifications) {
        NOTICES_MAX
    } else {
        LIST_MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::details::Row;
    use std::borrow::Cow;

    fn make_row(kind: Kind) -> Row {
        Row {
            label: String::new(),
            action: None,
            active: false,
            kind,
            icon: None,
            secured: false,
            quiet: false,
            note: Cow::Borrowed(""),
        }
    }

    #[test]
    fn volume_card_height_ignores_tab_and_content() {
        let mut devices = Options::default();
        devices.control = Some(Control::Volume);
        let mut apps = Options::default();
        apps.control = Some(Control::Volume);
        apps.audio = crate::dashboard::details::AudioPage::Applications;
        apps.rows = vec![make_row(Kind::Line)];
        let empty = Card::height(&devices);
        assert_eq!(empty, Card::height(&apps));
        apps.rows.clear();
        assert_eq!(empty, Card::height(&apps));
    }

    #[test]
    fn notice_rect_aligns_body_and_buttons_by_has_art() {
        let card = Rect::new(10, 20, 360, 400);
        let left = card.x + INSET;
        let width = card.width - 2 * INSET;

        let line_art = notice_rect(card, Kind::Line, 100, true).unwrap();
        let line_no_art = notice_rect(card, Kind::Line, 100, false).unwrap();
        assert_eq!(
            line_art,
            Rect::new(left + TEXT, 100, width - TEXT - TEXT_END, LINE)
        );
        assert_eq!(
            line_no_art,
            Rect::new(left + INSET, 100, width - INSET - TEXT_END, LINE)
        );

        let button = Kind::Button {
            x: 12,
            width: 80,
            first: true,
        };

        let btn_art = notice_rect(card, button, 120, true).unwrap();
        let btn_no_art = notice_rect(card, button, 120, false).unwrap();
        assert_eq!(btn_art.x, left + TEXT + 12);
        assert_eq!(btn_no_art.x, left + INSET + 12);
    }

    #[test]
    fn card_rows_tracks_has_art_per_notice_entry() {
        let mut options = Options::default();
        options.control = Some(Control::Notifications);
        options.rows = vec![
            make_row(Kind::Notice {
                id: 1,
                height: 120,
                has_art: true,
            }),
            make_row(Kind::Line),
            make_row(Kind::Button {
                x: 0,
                width: 64,
                first: true,
            }),
            make_row(Kind::Gap),
            make_row(Kind::Notice {
                id: 2,
                height: 120,
                has_art: false,
            }),
            make_row(Kind::Line),
            make_row(Kind::Button {
                x: 0,
                width: 64,
                first: true,
            }),
        ];
        options.index_history();
        let rect = Rect::new(0, 0, 360, 400);
        let rects: Vec<Rect> = Card::new(rect, &options, false)
            .rows(&options)
            .map(|(_, r)| r)
            .collect();
        let left = rect.x + INSET;

        assert_eq!(rects[1].x, left + TEXT);
        assert_eq!(rects[2].x, left + TEXT);
        assert_eq!(rects[5].x, left + INSET);
        assert_eq!(rects[6].x, left + INSET);
    }
}
