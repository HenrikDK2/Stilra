#[path = "widgets/colors.rs"]
mod colors;
#[path = "widgets/overflow.rs"]
mod overflow;
#[path = "widgets/status.rs"]
pub mod status;
pub use colors::Colors;
use overflow::TILE_PITCH;

use crate::providers::*;
use stilra_desktop::AppGroup;
use stilra_ui::{
    Rect,
    interact::{Focus, Interact},
};

/// Top of the switcher, and the pill size and pitch (design px).
const CELL_TOP: i32 = 12;
const CELL_PITCH: i32 = 30;
const CELL_SIZE: (i32, i32) = (40, 24);

/// What the rail's variable sections show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Workspace numbers (1..=10) of the switcher pills.
    pub numbers: Vec<usize>,
    pub apps: Vec<AppGroup>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// A switcher pill; its workspace number is `Rail::plan.numbers[index]`.
    Cell(Workspace),
    /// An app tile; its app is `Rail::plan.apps[index - numbers.len()]`.
    Dock(AppWindows),
    /// LIVE chip with its session count; 0 hides it.
    Live(u16),
    Status(Indicator),
    Layout(status::LayoutLabel),
    Tray(stilra_tray::ItemId),
    Hidden,
    Clock,
}

impl Kind {
    /// Not painted and not hit: a hidden status row or the LIVE chip without sessions.
    pub fn invisible(self) -> bool {
        matches!(self, Self::Hidden | Self::Live(0))
    }
}

pub struct Widget {
    pub rect: Rect,
    pub kind: Kind,
    /// An app tile that does not fit above the status group.
    pub overflow: bool,
}

pub struct Rail {
    pub widgets: Vec<Widget>,
    pub status: Rect,
    pub tray_top: i32,
    /// Separators inside the status card: above the chevron row, between groups.
    pub status_lines: [Rect; 2],
    /// Line between the switcher and the app section; empty without apps.
    pub separator: Rect,
    /// Top of the first app tile.
    pub dock_top: i32,
    pub plan: Plan,
    pub pointer: Interact,
    pub focus: Focus,
    pub live_open: bool,
}

impl Rail {
    pub fn new(
        h: i32,
        plan: Plan,
        desktop: &crate::desktop::Desktop,
        status: &impl Status,
    ) -> Self {
        let mut widgets = Vec::new();
        // Every control keeps its design size; on short outputs `fit_dock` hides the app
        // tiles that would reach the status group.
        let rect = Rect::new;
        let mut add = |rect, kind| {
            widgets.push(Widget {
                rect,
                kind,
                overflow: false,
            });
        };

        for (row, number) in plan.numbers.iter().enumerate() {
            add(
                rect(
                    16,
                    CELL_TOP + row as i32 * CELL_PITCH,
                    CELL_SIZE.0,
                    CELL_SIZE.1,
                ),
                Kind::Cell(desktop.workspace(number - 1)),
            )
        }

        let switcher_end = CELL_TOP + plan.numbers.len() as i32 * CELL_PITCH;
        let separator_top = switcher_end + 2;
        let dock_top = separator_top + 13;

        for (row, app) in plan.apps.iter().enumerate() {
            add(
                rect(14, dock_top + row as i32 * TILE_PITCH, 44, 44),
                Kind::Dock(desktop.windows_matching(&app.ids)),
            )
        }

        for _ in 0..crate::tray::SLOTS {
            add(Rect::default(), Kind::Hidden);
        }

        // Hidden until a capture session exists; `live/rail.rs` places it above the status group.
        add(rect(9, 0, 54, 44), Kind::Live(0));

        for _ in 0..status::SLOTS {
            add(Rect::default(), Kind::Hidden)
        }

        let clock_top = h - status::CLOCK_BOTTOM - status::CLOCK_HEIGHT;
        add(rect(8, clock_top, 56, status::CLOCK_HEIGHT), Kind::Clock);
        let mut rail = Self {
            widgets,
            status: Rect::default(),
            tray_top: 0,
            status_lines: [Rect::default(); 2],
            separator: if plan.apps.is_empty() {
                Rect::default()
            } else {
                rect(18, separator_top, 36, 1)
            },
            dock_top,
            plan,
            pointer: Interact::default(),
            focus: Focus::default(),
            live_open: false,
        };

        rail.update_status(status.indicators(), desktop.layout, |_| {});

        rail
    }

    /// Shows `values` in the status slots, packed against the clock, and moves the
    /// card, its separators and the cells when the visible set changes.
    pub fn update_status(
        &mut self,
        values: [Option<Indicator>; 10],
        layout: Option<status::LayoutLabel>,
        mut dirty: impl FnMut(usize),
    ) {
        let end = self.widgets.len() - 1;
        let start = end - status::SLOTS;
        let (chevron, icons) = values.split_last().expect("status includes a chevron");
        let mut visible = chevron
            .map(Kind::Status)
            .into_iter()
            .chain(layout.map(Kind::Layout))
            .chain(icons.iter().rev().flatten().copied().map(Kind::Status));

        for index in (start..end).rev() {
            let widget = &mut self.widgets[index];
            let kind = visible.next().unwrap_or(Kind::Hidden);

            if widget.kind == kind {
                continue;
            }

            widget.kind = kind;

            if kind.invisible() {
                self.pointer.forget(index);
                self.focus.forget(index);
            }

            dirty(index + 1);
        }

        let slots = std::array::from_fn(|slot| self.widgets[start + slot].kind);
        let clock_top = self.widgets[end].rect.y;
        let placement = status::place(clock_top, &slots);
        let mut moved = self.status != placement.card || self.status_lines != placement.lines;

        for (slot, rect) in placement.cells.into_iter().enumerate() {
            moved |= self.widgets[start + slot].rect != rect;
            self.widgets[start + slot].rect = rect;
        }

        self.status = placement.card;
        self.status_lines = placement.lines;
        self.place_tray();

        // A moved card repaints everything; the chip follows the card's top edge and
        // the dock fits above both.
        let live = self.reposition_live();

        if self.fit_dock() || live || moved {
            dirty(0);
        }
    }

    /// Index of the first app tile; the pills come before it.
    pub fn dock_start(&self) -> usize {
        self.plan.numbers.len()
    }

    /// Workspace number (1..=10) of widget `index` when it is a switcher pill.
    pub fn workspace_at(&self, index: usize) -> Option<usize> {
        self.plan.numbers.get(index).copied()
    }

    /// App of widget `index` when it is an app tile.
    pub fn app_at(&self, index: usize) -> Option<&AppGroup> {
        self.plan.apps.get(index.checked_sub(self.dock_start())?)
    }

    /// Refreshes workspace labels and states, and app marks, when their positions stay put.
    pub fn update_desktop(
        &mut self,
        numbers: &[usize],
        desktop: &crate::desktop::Desktop,
        dirty: &mut [bool],
    ) {
        let start = self.dock_start();

        for (index, widget) in self.widgets.iter_mut().enumerate() {
            let (before, after, next) = match widget.kind {
                Kind::Cell(_) => (
                    self.plan.numbers[index],
                    numbers[index],
                    Kind::Cell(desktop.workspace(numbers[index] - 1)),
                ),
                Kind::Dock(_) => (
                    index,
                    index,
                    Kind::Dock(desktop.windows_matching(&self.plan.apps[index - start].ids)),
                ),
                _ => continue,
            };

            let old = stilra_ui::retained::Widget::new(before, widget.kind, widget.rect);
            let new = stilra_ui::retained::Widget::new(after, next, widget.rect);
            dirty[index + 1] |= !old.same_pixels(&new);
            widget.kind = next;
        }

        self.plan.numbers.copy_from_slice(numbers);
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.widgets
            .iter()
            .position(|w| !w.invisible() && w.rect.contains(x, y))
    }
}

impl Widget {
    /// Not painted and not hit: see [`Kind::invisible`], or a dock overflow.
    pub fn invisible(&self) -> bool {
        self.overflow || self.kind.invisible()
    }

    pub fn paint_bounds(&self) -> Rect {
        match self.kind {
            Kind::Hidden => return Rect::default(),
            // Full card width: rings, dots and the focus outline stay inside.
            Kind::Status(_) | Kind::Layout(_) => {
                return Rect::new(8, self.rect.y - 2, 56, self.rect.height + 4);
            }
            _ => {}
        }

        let mut bounds = self.rect.inset(-4);

        if matches!(self.kind, Kind::Dock(..)) {
            // Running indicators sit at the rail edge, outside the app tile.
            bounds.width += bounds.x;
            bounds.x = 0;
        }

        bounds
    }
}
