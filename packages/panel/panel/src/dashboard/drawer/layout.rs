use super::tiles::{MEDIA, SLIDERS, TOGGLES, Tiles};
use super::{CONTROLS, Zone};
use crate::popup::Control;
use panel_media::Transport;
use stilra_ui::{
    Rect,
    widgets::{SettingsTile, Slider},
};

/// Right end of a split tile and of the volume row that opens the detail card.
const CHEVRON_ZONE: i32 = SettingsTile::CHEVRON_WIDTH;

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
    matches!(
        control,
        Control::Wifi | Control::Ethernet | Control::Vpn | Control::Bluetooth
    )
}

pub(crate) const PAD: i32 = 14;
const GAP: i32 = 8;
const HEADER_HEIGHT: i32 = 32;
const SLIDER_HEIGHT: i32 = 40;
const TILE_HEIGHT: i32 = 52;
const TILE_WIDTH: i32 = (CONTENT_WIDTH - GAP) / 2;
const MEDIA_HEIGHT: i32 = 60;
const ROW_HEIGHT: i32 = 48;
/// Width of the content column inside the glass; the glass starts right of the rail.
pub(crate) const CONTENT_WIDTH: i32 = 388;
const CONTENT_X: i32 = 86;
const GLASS_X: i32 = 72;
/// Layer surface width that holds the dashboard glass or a section popover.
pub(crate) const DASHBOARD_SURFACE: i32 = GLASS_X + GAP + GLASS_WIDTH;
pub(crate) const SECTION_SURFACE: i32 = GLASS_X + GAP + CONTENT_WIDTH;
pub(crate) const GLASS_WIDTH: i32 = 416;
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
    pub origin_y: i32,
    standalone: bool,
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
    /// Standalone controls use the same detail geometry without the dashboard tile.
    pub fn section(
        height: i32,
        anchor: Rect,
        control: Control,
        tiles: Tiles,
        (detail, device_height): (i32, i32),
    ) -> Self {
        let width = match control {
            Control::Volume => GLASS_WIDTH,
            Control::Battery => 288,
            _ => CONTENT_WIDTH,
        };

        let primary = match control {
            Control::Volume if detail == 0 => 56,
            Control::Brightness => 104,
            Control::Battery => 56,
            Control::Media => 60,
            _ => 0,
        };

        let sound_details = control == Control::Volume && detail > 0;

        let inset = if sound_details {
            GAP.min(height / 2)
        } else {
            0
        };
        let available = (height - 2 * inset).max(0);
        let needed = (primary + detail).min(available);

        // Keep the tabs where Devices put them when Applications needs less space.
        let reserve = if sound_details {
            needed.max(device_height).min(available)
        } else {
            needed
        };
        let top = (anchor.center().1 - 28).clamp(inset, height - reserve - inset);
        let glass = Rect::new(GLASS_X + GAP, top, width, needed);
        let mut controls = [Rect::default(); CONTROLS.len()];

        if primary > 0
            && let Some(slot) = super::slot_of(control)
        {
            controls[slot] = if control == Control::Media {
                Rect::new(glass.x, glass.y + 8, glass.width, glass.height - 16)
            } else {
                glass.inset(8)
            };

            if control == Control::Brightness {
                controls[slot].y += 44;
                controls[slot].height -= 44;
            }
        }

        Self {
            glass,
            origin_y: anchor.y + anchor.height / 2,
            standalone: true,
            header: Rect::default(),
            detail: Rect::new(glass.x, glass.y, width, detail.min(needed)),
            controls,
            tiles,
        }
    }

    pub fn new(height: i32, tiles: &Tiles, header: bool, opened: Option<Opened>) -> Self {
        let stack = Self::stack(tiles, header, opened);
        let needed = stack.height;
        let glass = Rect::new(
            GLASS_X + GAP,
            (height - needed).max(0),
            GLASS_WIDTH,
            needed.min(height),
        );

        // On outputs shorter than the content the rows shrink proportionally.
        let fit = |rect: Rect| {
            let top = glass.y + rect.y * glass.height / needed;
            let bottom = glass.y + (rect.y + rect.height) * glass.height / needed;

            Rect::new(rect.x + GAP, top, rect.width, bottom - top)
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
            origin_y: height - 82,
            standalone: false,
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

    /// The part of control `index` that a click at `(x, y)` lands on.
    pub fn zone(&self, index: usize, x: i32, y: i32) -> Zone {
        let rect = self.controls[index];
        let control = CONTROLS[index];
        let right_end = x >= rect.x + rect.width - CHEVRON_ZONE;

        match control {
            Control::Notifications => return Zone::Chevron,
            _ if right_end && (is_split(control) || control == Control::Volume) => {
                return Zone::Chevron;
            }
            _ => {}
        }

        if control == Control::Media {
            if self.standalone && Self::media_name(rect).contains(x, y) {
                return Zone::MediaName;
            }

            return SettingsTile::transport_bounds(rect)
                .into_iter()
                .zip([Transport::Previous, Transport::PlayPause, Transport::Next])
                .find_map(|(button, action)| {
                    button.contains(x, y).then_some(Zone::Transport(action))
                })
                .unwrap_or(Zone::Body);
        }

        if !SLIDERS.contains(&index) {
            return Zone::Body;
        }

        let track = self.slider_track(index);

        if x < track.x {
            Zone::Icon
        } else {
            Zone::Track(Slider::percent_at(track, x))
        }
    }

    pub fn media_name(rect: Rect) -> Rect {
        Rect::from_edges(
            rect.x + 58,
            rect.center().1 - 18,
            rect.right() - 100,
            rect.center().1 + 1,
        )
    }

    pub fn slider_track(&self, index: usize) -> Rect {
        let area = self.controls[index];
        let expander = has_chevron(CONTROLS[index]);

        if self.standalone {
            section_level_track(area, expander)
        } else {
            Slider::control_track(area, expander)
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

pub fn section_level_track(area: Rect, expander: bool) -> Rect {
    if !expander {
        return Rect::new(area.x + 10, area.center().1 - 3, area.width - 66, 5);
    }

    let mut track = Slider::control_track(area, expander);
    track.x += 2;
    track.width -= 49;

    track
}
