//! The animated gap a dragged folder opens in Bookmarks, like an app over the dock.
use crate::app::sidebar::Sections;

use stilra_app::ui::{Brush, IconKind, Rect, interact::State, widgets::InsertGap};

use stilra_sys::time::monotonic_ns;

use super::super::{ROW_HEIGHT, Row, Sidebar};
use crate::app::{App, theme::Animations};

/// Insertion index in the list without the dragged row, and that row's own index.
pub(in crate::app) type Slot = (usize, Option<usize>);

#[derive(Default)]
pub(in crate::app) struct Gap {
    gap: InsertGap,
    slot: Option<usize>,
    name: String,
    /// Dropped: the gap stays open until the saved list replaces it.
    landing: bool,
    moving: bool,
}

impl Gap {
    pub(in crate::app) fn shift(&self, index: usize) -> i32 {
        self.gap.offset(index)
    }

    pub(in crate::app) fn landing(&self) -> bool {
        self.landing
    }

    pub(in crate::app) fn slot(&self) -> Option<usize> {
        self.slot
    }

    /// The row being reordered is hidden while its gap is open.
    pub(in crate::app) fn hidden(&self, index: usize) -> bool {
        self.slot.is_some() && self.gap.source() == Some(index)
    }

    /// Samples the easing; true while a repaint is due.
    pub(in crate::app) fn advance(&mut self, now: u64) -> bool {
        let moving = self
            .gap
            .advance(clock(now, stilra_os::time::scale()))
            .is_some();

        std::mem::replace(&mut self.moving, moving) || moving
    }

    /// The next frame while the gap eases, so a missed frame callback cannot stall it.
    pub(in crate::app) fn deadline(&self, now: u64) -> Option<u64> {
        self.moving.then(|| now + FRAME_NS)
    }
}

const FRAME_NS: u64 = 8_333_333;

impl Sidebar {
    /// The part of the gap already opened, where the dragged folder is drawn.
    fn gap_rect(&self, area: Rect) -> Option<Rect> {
        let slot = self.edits.gap.slot?;
        let mut prev: Option<usize> = None;
        let (mut span, mut top, mut next) = (None, None, self.bookmarks.len());
        let (mut index, mut compact) = (0, 0);

        for (rect, row) in self.rows(area) {
            match row {
                Row::Section(super::super::BOOKMARKS, _) => {
                    span = Some((rect.x, rect.width));
                    if slot == 0 {
                        top = Some(rect.bottom());
                    }
                }
                Row::Bookmark(_) => {
                    let hidden = self.edits.gap.hidden(index);
                    index += 1;

                    if hidden {
                        continue;
                    }

                    if compact + 1 == slot {
                        top = Some(rect.bottom());
                        prev = Some(index - 1);
                    } else if compact == slot {
                        next = index - 1;
                    }

                    compact += 1;
                }
                _ => {}
            }
        }

        let (x, width) = span?;
        // The neighbours' own offsets: the hidden row between them closes as the gap opens,
        // so together they always add up to one row.
        let between = next as i32 - prev.map_or(-1, |prev| prev as i32) - 1;
        let apart = self.edits.gap.shift(next) - prev.map_or(0, |prev| self.edits.gap.shift(prev));
        let open = (between * ROW_HEIGHT + apart).clamp(0, ROW_HEIGHT);

        Some(Rect::new(x, top?, width, open))
    }

    /// Whether the pointer is inside the opened gap, which keeps its slot.
    pub(in crate::app) fn in_gap(&self, area: Rect, (x, y): (i32, i32)) -> Option<usize> {
        let slot = self.edits.gap.slot?;

        self.gap_rect(area)
            .filter(|rect| rect.contains(x, y))
            .map(|_| slot)
    }

    pub(in crate::app) fn paint_ghost(&self, brush: &mut Brush, area: Rect) {
        let Some(rect) = self.gap_rect(area).filter(|rect| rect.height > 0) else {
            return;
        };

        let clip = brush.painter.clip();
        brush
            .painter
            .set_clip(rect.intersection(clip).intersection(area));
        let rect = super::super::layout::child(rect);
        Sections::paint_icon_link_eased(
            brush,
            Rect::new(
                rect.x,
                rect.y + (rect.height - ROW_HEIGHT) / 2,
                rect.width,
                ROW_HEIGHT,
            ),
            IconKind::Folder,
            &self.edits.gap.name,
            State::default(),
            (0.0, 0, 0.0),
        );
        brush.painter.set_clip(clip);
    }
}

impl App {
    fn retarget_gap(&mut self, open: Option<Slot>, animate: bool) {
        let count = self.sidebar.bookmarks.len() + 1;
        let gap = &mut self.sidebar.edits.gap;
        gap.slot = open.map(|(slot, _)| slot);
        gap.gap.target(
            count,
            ROW_HEIGHT,
            open,
            clock(monotonic_ns(), stilra_os::time::scale()),
            animate,
        );
        self.damage.add(self.layout.sidebar);
    }

    fn gap_animates(&self) -> bool {
        self.settings.animations == Animations::On
    }

    /// Opens, moves or closes the gap; `name` labels the dragged folder.
    pub(in crate::app) fn set_bookmark_gap(&mut self, open: Option<(Slot, &str)>) {
        if self.sidebar.edits.gap.landing {
            return;
        }

        if let Some((_, name)) = open
            && self.sidebar.edits.gap.name != name
        {
            self.sidebar.edits.gap.name = name.to_owned();
        }

        let animate = self.gap_animates();
        self.retarget_gap(open.map(|(slot, _)| slot), animate);
    }

    /// Drop accepted: the ghost stays until the saved bookmark takes its place.
    pub(in crate::app) fn land_bookmark_gap(&mut self) {
        self.sidebar.edits.gap.landing = true;
    }

    /// Closes the gap with easing, also after a drop that saved nothing.
    pub(in crate::app) fn close_bookmark_gap(&mut self) {
        self.sidebar.edits.gap.landing = false;
        let animate = self.gap_animates();
        self.retarget_gap(None, animate);
    }

    /// The saved list arrived: the real row replaces the ghost without a jump.
    pub(in crate::app) fn bookmarks_replaced(&mut self) {
        if std::mem::take(&mut self.sidebar.edits.gap.landing) {
            self.retarget_gap(None, false);
        }
    }
}

fn clock(now: u64, rate: u32) -> u64 {
    stilra_os::time::animation_ns(now, rate)
}

#[test]
fn stationary_gap_schedules_until_final_damage() {
    let mut gap = Gap::default();
    gap.gap.target(3, ROW_HEIGHT, Some((1, None)), 0, true);
    assert!(gap.advance(1));
    assert!(gap.deadline(1).is_some());
    assert!(gap.advance(5_000_000_000));
    assert_eq!(gap.shift(1), ROW_HEIGHT);
    assert!(gap.deadline(5_000_000_000).is_none());
    assert!(!gap.advance(5_000_000_001));
}

#[test]
fn bookmark_gap_reaches_the_same_position_in_less_real_time() {
    let at = |now, rate| {
        let mut gap = InsertGap::default();
        gap.target(3, ROW_HEIGHT, Some((1, None)), clock(0, rate), true);
        gap.advance(clock(now, rate));
        gap.offset(1)
    };
    let partway = at(75_000_000, 1);
    assert!(partway > 0 && partway < ROW_HEIGHT);
    assert_eq!(at(18_750_000, 4), partway);
    assert_eq!(at(37_500_000, 4), ROW_HEIGHT);
}
