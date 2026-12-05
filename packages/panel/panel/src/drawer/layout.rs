use super::tiles::{MEDIA, SLIDERS, TOGGLES, Tiles};
use super::{CONTROLS, Zone};
use crate::popup::Control;
use panel_media::Transport;
use stilra_ui::{Rect, widgets::Slider};

/// Right edge strip of a row that opens its detail.
const CHEVRON_ZONE: i32 = 32;

/// Rows that can open a detail view show a chevron at their right edge.
pub fn has_chevron(control: Control) -> bool {
    !matches!(
        control,
        Control::Dnd | Control::NightLight | Control::Brightness | Control::Media
    )
}

/// Width of one media transport button.
const TRANSPORT_WIDTH: i32 = 28;

/// Previous, play or pause, and next buttons at the right edge of the media card.
pub fn media_buttons(row: Rect) -> [Rect; 3] {
    let left = row.x + row.width - 8 - 3 * TRANSPORT_WIDTH;

    std::array::from_fn(|button| {
        Rect::new(
            left + button as i32 * TRANSPORT_WIDTH,
            row.y + (row.height - TRANSPORT_WIDTH) / 2,
            TRANSPORT_WIDTH,
            TRANSPORT_WIDTH,
        )
    })
}

/// The draggable track of a slider row: after the icon, before the percent text.
pub fn slider_track(row: Rect) -> Rect {
    Rect::new(
        row.x + 46,
        row.y + row.height / 2 - 3,
        row.width - 46 - 82,
        6,
    )
}

const PAD: i32 = 14;
const GAP: i32 = 8;
const TILE_HEIGHT: i32 = 52;
const SLIDER_HEIGHT: i32 = 44;
const MEDIA_HEIGHT: i32 = 64;
const ROW_HEIGHT: i32 = 44;
/// Width of the content column inside the glass; the glass starts right of the rail.
const CONTENT_WIDTH: i32 = 304;
const CONTENT_X: i32 = 94;
const TILE_WIDTH: i32 = 148;
const GLASS_X: i32 = 80;
const GLASS_WIDTH: i32 = 332;
/// Tallest inline detail card.
const DETAIL_HEIGHT: i32 = 150;
/// Height of the note shown when no control exists.
pub const EMPTY_HEIGHT: i32 = 36;

/// Dashboard geometry in logical coordinates relative to the parent layer surface.
///
/// Rows stack from the glass top: a two-column tile grid (a lone last tile spans the
/// full width), slider rows, then the media, notification and system rows. Hidden
/// tiles take no space.
#[derive(Clone, Copy)]
pub struct Layout {
    pub glass: Rect,
    /// Where an inline detail replaces the top of the dashboard body.
    pub detail: Rect,
    pub controls: [Rect; CONTROLS.len()],
    pub tiles: Tiles,
}

impl Layout {
    /// `reserve_detail` keeps the glass tall enough for an inline detail card.
    pub fn new(height: i32, tiles: &Tiles, reserve_detail: bool) -> Self {
        let (rows, content) = Self::stack(tiles);

        let needed = if reserve_detail {
            content.max(2 * PAD + DETAIL_HEIGHT)
        } else {
            content
        };
        let glass = Rect::new(
            GLASS_X,
            (height - needed).max(0),
            GLASS_WIDTH,
            needed.min(height),
        );

        // On outputs shorter than the content the rows shrink proportionally.
        let fit = |offset: i32| glass.y + offset * glass.height / needed;
        let controls = std::array::from_fn(|slot| {
            let row = rows[slot];

            if !tiles.shown(slot) {
                return Rect::default();
            }

            Rect::new(
                row.x,
                fit(row.y),
                row.width,
                fit(row.y + row.height) - fit(row.y),
            )
        });

        let detail = Rect::new(
            CONTENT_X,
            glass.y + PAD,
            CONTENT_WIDTH,
            (glass.height - 2 * PAD).min(DETAIL_HEIGHT),
        );

        Self {
            glass,
            detail,
            controls,
            tiles: *tiles,
        }
    }

    /// The control row under `(x, y)`.
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.controls.iter().position(|rect| rect.contains(x, y))
    }

    /// The part of control `index` that a click at column `x` lands on.
    pub fn zone(&self, index: usize, x: i32) -> Zone {
        let rect = self.controls[index];
        let control = CONTROLS[index];

        if has_chevron(control) && x >= rect.x + rect.width - CHEVRON_ZONE {
            return Zone::Chevron;
        }

        if control == Control::Media {
            let [previous, toggle, next] = media_buttons(rect);

            return match x {
                x if x >= next.x => Zone::Transport(Transport::Next),
                x if x >= toggle.x => Zone::Transport(Transport::PlayPause),
                x if x >= previous.x => Zone::Transport(Transport::Previous),
                _ => Zone::Body,
            };
        }

        if !SLIDERS.contains(&index) {
            return Zone::Body;
        }

        let track = slider_track(rect);

        if x < track.x {
            Zone::Icon
        } else {
            Zone::Track(Slider::percent_at(track, x))
        }
    }

    /// Row rectangles from the glass top at design size, and the glass height they need.
    fn stack(tiles: &Tiles) -> ([Rect; CONTROLS.len()], i32) {
        let mut rows = [Rect::default(); CONTROLS.len()];
        let toggles = tiles.count(TOGGLES);

        for slot in tiles.slots().filter(|slot| TOGGLES.contains(slot)) {
            let rank = tiles.rank(TOGGLES, slot);
            let lone = rank + 1 == toggles && toggles % 2 == 1;

            let (x, width) = if lone {
                (CONTENT_X, CONTENT_WIDTH)
            } else {
                (CONTENT_X + rank as i32 % 2 * (TILE_WIDTH + GAP), TILE_WIDTH)
            };
            let y = PAD + rank as i32 / 2 * (TILE_HEIGHT + GAP);

            rows[slot] = Rect::new(x, y, width, TILE_HEIGHT);
        }

        let mut cursor = PAD + toggles.div_ceil(2) as i32 * (TILE_HEIGHT + GAP);

        for slot in tiles.slots().filter(|slot| !TOGGLES.contains(slot)) {
            let row_height = match slot {
                6..8 => SLIDER_HEIGHT,
                MEDIA => MEDIA_HEIGHT,
                _ => ROW_HEIGHT,
            };

            rows[slot] = Rect::new(CONTENT_X, cursor, CONTENT_WIDTH, row_height);
            cursor += row_height + GAP;
        }

        if tiles.slots().next().is_none() {
            return (rows, 2 * PAD + EMPTY_HEIGHT);
        }

        (rows, cursor - GAP + PAD)
    }
}
