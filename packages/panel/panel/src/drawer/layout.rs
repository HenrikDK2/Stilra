use super::tiles::{MEDIA, SLIDERS, TOGGLES, Tiles};
use super::{CONTROLS, Zone};
use crate::popup::Control;
use panel_media::Transport;
use stilra_ui::{Rect, widgets::Slider};

/// Right end of a split tile and of the volume row that opens the detail card.
pub const CHEVRON_ZONE: i32 = 36;

/// Rows that open a detail card under them.
pub fn has_chevron(control: Control) -> bool {
    matches!(
        control,
        Control::Wifi
            | Control::Ethernet
            | Control::Vpn
            | Control::Bluetooth
            | Control::Volume
            | Control::Notifications
    )
}

/// Tiles split in two: the left part switches, the chevron part expands.
pub fn is_split(control: Control) -> bool {
    matches!(control, Control::Wifi | Control::Vpn | Control::Bluetooth)
}

/// Width of one media transport button.
const TRANSPORT_WIDTH: i32 = 30;

/// Previous, play or pause, and next buttons at the right edge of the media card.
pub fn media_buttons(row: Rect) -> [Rect; 3] {
    let left = row.x + row.width - 10 - 3 * TRANSPORT_WIDTH;

    std::array::from_fn(|button| {
        Rect::new(
            left + button as i32 * TRANSPORT_WIDTH,
            row.y + (row.height - TRANSPORT_WIDTH) / 2,
            TRANSPORT_WIDTH,
            TRANSPORT_WIDTH,
        )
    })
}

/// Start of a slider track: right of the icon button.
const TRACK_LEFT: i32 = 44;

/// The draggable track of a slider row: after the icon, before the chevron if any.
pub fn slider_track(row: Rect, chevron: bool) -> Rect {
    let right = if chevron { CHEVRON_ZONE + 14 } else { 14 };

    Rect::new(
        row.x + TRACK_LEFT,
        row.y + row.height / 2 - 3,
        row.width - TRACK_LEFT - right,
        6,
    )
}

const PAD: i32 = 14;
const GAP: i32 = 8;
const HEADER_HEIGHT: i32 = 32;
const SLIDER_HEIGHT: i32 = 40;
const TILE_HEIGHT: i32 = 52;
const TILE_WIDTH: i32 = 148;
const MEDIA_HEIGHT: i32 = 60;
const ROW_HEIGHT: i32 = 48;
/// Width of the content column inside the glass; the glass starts right of the rail.
const CONTENT_WIDTH: i32 = 304;
const CONTENT_X: i32 = 94;
const GLASS_X: i32 = 80;
const GLASS_WIDTH: i32 = 332;
/// Height of the note shown when no control exists.
pub const EMPTY_HEIGHT: i32 = 36;

/// The detail card open under its row: control slot, current height (animated) and the
/// full height used to scale the gap during both animation directions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opened {
    pub slot: usize,
    pub height: i32,
    pub full_height: i32,
}

/// Dashboard geometry in logical coordinates relative to the parent layer surface.
///
/// Rows stack from the glass top: the header (battery), slider rows, a two-column tile
/// grid (a lone last tile spans the full width), then media and notifications. An open
/// detail card sits directly under its row and pushes the rows below it down. Hidden
/// controls take no space.
#[derive(Clone, Copy)]
pub struct Layout {
    pub glass: Rect,
    /// The battery pill and action buttons; empty without them.
    pub header: Rect,
    /// The open detail card; empty while none is open.
    pub detail: Rect,
    pub controls: [Rect; CONTROLS.len()],
    pub tiles: Tiles,
}

/// Row rectangles at design size from the glass top.
struct Stack {
    rows: [Rect; CONTROLS.len()],
    header: Rect,
    card: Rect,
    height: i32,
}

impl Layout {
    pub fn new(height: i32, tiles: &Tiles, header: bool, opened: Option<Opened>) -> Self {
        let stack = Self::stack(tiles, header, opened);
        let needed = stack.height;
        let glass = Rect::new(
            GLASS_X,
            (height - needed).max(0),
            GLASS_WIDTH,
            needed.min(height),
        );

        // On outputs shorter than the content the rows shrink proportionally.
        let fit = |rect: Rect| {
            let top = glass.y + rect.y * glass.height / needed;
            let bottom = glass.y + (rect.y + rect.height) * glass.height / needed;

            Rect::new(rect.x, top, rect.width, bottom - top)
        };

        let controls = std::array::from_fn(|slot| {
            if !tiles.shown(slot) {
                return Rect::default();
            }

            fit(stack.rows[slot])
        });

        let shown = |rect: Rect| {
            if rect.height > 0 {
                fit(rect)
            } else {
                Rect::default()
            }
        };

        Self {
            glass,
            header: shown(stack.header),
            detail: shown(stack.card),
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
        let right_end = x >= rect.x + rect.width - CHEVRON_ZONE;

        match control {
            Control::Ethernet | Control::Notifications => return Zone::Chevron,
            Control::Wifi | Control::Vpn | Control::Bluetooth if right_end => {
                return Zone::Chevron;
            }
            Control::Volume if right_end => return Zone::Chevron,
            _ => {}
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

        let track = slider_track(rect, has_chevron(control));

        if x < track.x {
            Zone::Icon
        } else {
            Zone::Track(Slider::percent_at(track, x))
        }
    }

    /// Rows at design size from the glass top, and the glass height they need.
    fn stack(tiles: &Tiles, header: bool, opened: Option<Opened>) -> Stack {
        let mut stack = Stack {
            rows: [Rect::default(); CONTROLS.len()],
            header: Rect::default(),
            card: Rect::default(),
            height: 0,
        };

        let mut cursor = PAD;

        if header {
            stack.header = Rect::new(CONTENT_X, cursor, CONTENT_WIDTH, HEADER_HEIGHT);
            cursor += HEADER_HEIGHT + GAP;
        }

        // Puts the open card under the line just placed when it holds the card's slot.
        let card_after = |stack: &mut Stack, cursor: &mut i32, line: &[usize]| {
            let Some(opened) = opened.filter(|opened| line.contains(&opened.slot)) else {
                return;
            };

            stack.card = Rect::new(CONTENT_X, *cursor, CONTENT_WIDTH, opened.height);
            *cursor += opened.height + GAP * opened.height / opened.full_height.max(1);
        };

        for slot in tiles.slots().filter(|slot| SLIDERS.contains(slot)) {
            stack.rows[slot] = Rect::new(CONTENT_X, cursor, CONTENT_WIDTH, SLIDER_HEIGHT);
            cursor += SLIDER_HEIGHT + GAP;
            card_after(&mut stack, &mut cursor, &[slot]);
        }

        // Fixed storage: layout runs on every pointer move.
        let mut toggles = [0; TOGGLES.end - TOGGLES.start];
        let mut count = 0;

        for slot in tiles.slots().filter(|slot| TOGGLES.contains(slot)) {
            toggles[count] = slot;
            count += 1;
        }

        for line in toggles[..count].chunks(2) {
            for (column, &slot) in line.iter().enumerate() {
                let (x, width) = match line.len() {
                    1 => (CONTENT_X, CONTENT_WIDTH),
                    _ => (CONTENT_X + column as i32 * (TILE_WIDTH + GAP), TILE_WIDTH),
                };

                stack.rows[slot] = Rect::new(x, cursor, width, TILE_HEIGHT);
            }

            cursor += TILE_HEIGHT + GAP;
            card_after(&mut stack, &mut cursor, line);
        }

        for slot in tiles.slots().filter(|slot| *slot >= MEDIA) {
            let row_height = if slot == MEDIA {
                MEDIA_HEIGHT
            } else {
                ROW_HEIGHT
            };

            stack.rows[slot] = Rect::new(CONTENT_X, cursor, CONTENT_WIDTH, row_height);
            cursor += row_height + GAP;
            card_after(&mut stack, &mut cursor, &[slot]);
        }

        stack.height = if tiles.slots().next().is_none() && !header {
            2 * PAD + EMPTY_HEIGHT
        } else {
            cursor - GAP + PAD
        };

        stack
    }
}
