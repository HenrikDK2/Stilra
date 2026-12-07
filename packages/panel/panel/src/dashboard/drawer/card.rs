//! Geometry of the detail card that opens under a dashboard row.

use crate::details::{Kind, LevelTarget, Options, Prompt, Row};
use crate::popup::Control;
use stilra_ui::Rect;

/// Card header: round icon, title and the optional switch.
const HEADER: i32 = 56;
const ROW: i32 = 36;
const SECTION: i32 = 28;
const LEVEL: i32 = 40;
/// Password or reply field under the selected row.
const ENTRY: i32 = 40;
const BOTTOM: i32 = 8;
/// Tallest list part; longer lists scroll with the selection.
const LIST_MAX: i32 = 6 * ROW;
/// Line shown when the list is empty.
const EMPTY: i32 = 36;
const ICON: i32 = 36;

/// Cards with an on/off switch in their header.
pub fn has_switch(control: Control) -> bool {
    matches!(
        control,
        Control::Wifi | Control::Bluetooth | Control::Notifications
    )
}

fn row_height(row: &Row) -> i32 {
    match row.kind {
        Kind::Item | Kind::Text => ROW,
        Kind::Section => SECTION,
        Kind::Level(..) => LEVEL,
    }
}

/// Part of the detail card under the pointer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CardHit {
    /// The header switch.
    Switch,
    /// A list row by index.
    Row(usize),
    PairingAnswer(bool),
    /// The track of an application volume row, with the level under the pointer.
    Level {
        row: usize,
        target: LevelTarget,
        percent: u8,
    },
    /// The mute button of an application volume row, with the state it is in now.
    Mute {
        row: usize,
        target: LevelTarget,
        muted: bool,
    },
}

impl CardHit {
    pub fn pointer_hit(self) -> stilra_ui::interact::PointerHit<Self> {
        use stilra_ui::interact::{PointerHit, ResizeCursor};

        match self {
            Self::Level { .. } => PointerHit::Resize(ResizeCursor::Horizontal),
            _ => PointerHit::Action(self),
        }
    }

    /// The list row this part belongs to.
    pub fn row(self) -> Option<usize> {
        match self {
            Self::Switch | Self::PairingAnswer(_) => None,
            Self::Row(row) | Self::Level { row, .. } | Self::Mute { row, .. } => Some(row),
        }
    }
}

/// The card at `rect` for the list in `options`: which rows show and where.
#[derive(Clone, Copy)]
pub struct Card {
    pub rect: Rect,
    first: usize,
    end: usize,
    /// The text entry sits under the selected row.
    entry: bool,
}

impl Card {
    pub fn new(rect: Rect, options: &Options) -> Self {
        let entry = options.reply.is_some();
        let (first, end) = window(options, entry);

        Self {
            rect,
            first,
            end,
            entry,
        }
    }

    /// Full height of the card for `options`.
    pub fn height(options: &Options) -> i32 {
        let card = Self::new(Rect::default(), options);
        let list: i32 = options.rows[card.first..card.end]
            .iter()
            .map(row_height)
            .sum();
        let entry = if card.entry { ENTRY } else { 0 };
        let list = if options.rows.is_empty() { EMPTY } else { list };

        HEADER + list + entry + BOTTOM
    }

    /// The round icon of the header.
    pub fn icon(&self) -> Rect {
        Rect::new(self.rect.x + 12, self.rect.y + 10, ICON, ICON)
    }

    /// The header title line.
    pub fn title(&self) -> Rect {
        Rect::new(
            self.rect.x + 60,
            self.rect.y + 10,
            self.rect.width - 130,
            ICON,
        )
    }

    /// The header switch; toggles the service.
    pub fn switch(&self) -> Rect {
        Rect::new(
            self.rect.x + self.rect.width - 60,
            self.rect.y + 10,
            48,
            ICON,
        )
    }

    /// The line under the header that says the list is empty.
    pub fn empty(&self) -> Rect {
        self.inset(self.rect.y + HEADER, EMPTY)
    }

    /// Visible rows and their rectangles, top to bottom.
    pub fn rows<'a>(&self, options: &'a Options) -> impl Iterator<Item = (usize, Rect)> + 'a {
        let card = *self;
        let mut y = self.rect.y + HEADER;

        (card.first..card.end).map(move |index| {
            let height = row_height(&options.rows[index]);
            let rect = card.inset(y, height);

            y += height;

            if card.entry && index == options.selected {
                y += ENTRY;
            }

            (index, rect)
        })
    }

    /// The text entry under the selected row while a prompt is open.
    pub fn entry(&self, options: &Options) -> Option<Rect> {
        if !self.entry {
            return None;
        }

        let (_, row) = self
            .rows(options)
            .find(|(index, _)| *index == options.selected)?;

        Some(Rect::new(
            row.x + 8,
            row.y + row.height + 2,
            row.width - 16,
            ENTRY - 6,
        ))
    }

    /// The part of the card under `(x, y)`.
    pub fn hit(&self, options: &Options, x: i32, y: i32) -> Option<CardHit> {
        if let Some((Prompt::Bluetooth(_, kind), _)) = &options.reply {
            let entry = self.entry(options).filter(|entry| entry.contains(x, y))?;
            let button_width = 48;

            if x >= entry.x + entry.width - button_width {
                return Some(CardHit::PairingAnswer(false));
            }

            if x >= entry.x + entry.width - 2 * button_width
                && !matches!(
                    kind,
                    panel_system::bluetooth::PairingPrompt::DisplayPasskey(_)
                )
            {
                return Some(CardHit::PairingAnswer(true));
            }

            return None;
        }

        if self.switch().contains(x, y) {
            return Some(CardHit::Switch);
        }

        let (index, rect) = self.rows(options).find(|(_, rect)| rect.contains(x, y))?;

        if !options.rows[index].selectable() {
            return None;
        }

        let track = level_track(rect);

        match options.rows[index].kind {
            Kind::Level(target, _, muted) if level_mute(rect).contains(x, y) => {
                Some(CardHit::Mute {
                    row: index,
                    target,
                    muted,
                })
            }
            Kind::Level(target, _, _) if x >= track.x - 8 => Some(CardHit::Level {
                row: index,
                target,
                percent: stilra_ui::widgets::Slider::percent_at(track, x),
            }),
            _ => Some(CardHit::Row(index)),
        }
    }

    fn inset(&self, y: i32, height: i32) -> Rect {
        Rect::new(self.rect.x + 6, y, self.rect.width - 12, height)
    }
}

/// Track of an application volume row, between its label and the mute button.
pub fn level_track(row: Rect) -> Rect {
    Rect::new(row.x + 130, row.y + row.height / 2 - 3, row.width - 174, 6)
}

/// Mute button at the right end of an application volume row.
pub fn level_mute(row: Rect) -> Rect {
    Rect::new(row.x + row.width - 36, row.y + 6, 28, 28)
}

/// App icon cell at the left end of an application volume row.
pub fn level_icon(row: Rect) -> Rect {
    Rect::new(row.x + 6, row.y + 6, 28, 28)
}

/// First and end index of the rows that fit `LIST_MAX`, keeping the selection visible.
fn window(options: &Options, entry: bool) -> (usize, usize) {
    let rows = &options.rows;
    let extra = |index: usize| {
        if entry && index == options.selected {
            ENTRY
        } else {
            0
        }
    };

    let span = |from: usize, to: usize| -> i32 {
        (from..to)
            .map(|index| row_height(&rows[index]) + extra(index))
            .sum()
    };

    let selected = options.selected.min(rows.len().saturating_sub(1));
    let mut first = 0;

    while first < selected && span(first, selected + 1) > LIST_MAX {
        first += 1;
    }

    let mut end = first;

    while end < rows.len() && span(first, end + 1) <= LIST_MAX {
        end += 1;
    }

    (first, end.max((first + 1).min(rows.len())))
}
