mod colors;
mod overflow;
pub mod status;
pub use colors::Colors;
pub(crate) use overflow::{TILE_HEIGHT, TILE_PITCH};

/// Distance before a rail press becomes a drag, in logical pixels.
pub(crate) fn drag_started(from: (i32, i32), to: (i32, i32)) -> bool {
    from.0.abs_diff(to.0).max(from.1.abs_diff(to.1)) >= 5
}

use crate::status::providers::*;
use stilra_desktop::AppGroup;
use stilra_ui::{
    Rect,
    interact::{Focus, PointerFeedback, PointerHit},
};

/// Top of the switcher, and the pill size and pitch (design px).
const CELL_TOP: i32 = 12;
const CELL_PITCH: i32 = 28;
const CELL_SIZE: (i32, i32) = (40, 24);

/// What the rail's variable sections show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Workspace numbers (1..=10) of the switcher pills.
    pub numbers: Vec<usize>,
    pub apps: Vec<AppGroup>,
    /// The output the rail is on.
    pub output: Option<stilra_wlclient::OutputId>,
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
    ZeroTier {
        running: bool,
        open: bool,
    },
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

#[derive(Clone, Copy)]
pub struct Widget {
    pub rect: Rect,
    pub kind: Kind,
    /// A workspace or app tile that does not fit above the status group.
    pub overflow: bool,
}

pub struct Rail {
    pub widgets: Vec<Widget>,
    pub tray_top: i32,
    pub compact: bool,
    pub indicator_line: Rect,
    /// Line between the switcher and the app section; empty without apps.
    pub separator: Rect,
    /// Top of the first app tile.
    pub dock_top: i32,
    pub plan: Plan,
    pub pointer: PointerFeedback<usize>,
    pub(crate) pressed_window: Option<u64>,
    pub(crate) pointer_sample: u64,
    pub focus: Focus,
    pub live_open: bool,
    /// Pulse index of the default microphone while it is muted.
    pub mic_source: Option<u32>,
}

impl Rail {
    pub fn new(
        h: i32,
        plan: Plan,
        desktop: &crate::session::desktop::Desktop,
        status: &impl Status,
    ) -> Self {
        // The fixed tail contains the tray, LIVE chip, status slots and clock.
        let tail = crate::rail::tray::SLOTS + 1 + status::SLOTS + 1;
        let mut widgets = Vec::with_capacity(plan.numbers.len() + plan.apps.len() + tail);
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
                Kind::Cell(desktop.workspace_on(plan.output, number - 1)),
            )
        }

        let switcher_end = CELL_TOP + plan.numbers.len() as i32 * CELL_PITCH;
        let separator_top = switcher_end + 4;
        let dock_top = separator_top + 1 + 8;

        for (row, app) in plan.apps.iter().enumerate() {
            add(
                rect(14, dock_top + row as i32 * TILE_PITCH, 44, 44),
                Kind::Dock(desktop.windows_matching(&app.ids)),
            )
        }

        for _ in 0..crate::rail::tray::SLOTS {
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
            tray_top: 0,
            compact: false,
            indicator_line: Rect::default(),
            separator: if plan.apps.is_empty() {
                Rect::default()
            } else {
                rect(18, separator_top, 36, 1)
            },
            dock_top,
            plan,
            pointer: PointerFeedback::default(),
            pointer_sample: 0,
            pressed_window: None,
            focus: Focus::default(),
            live_open: false,
            mic_source: None,
        };

        rail.update_status(
            status.indicators(),
            (desktop.layout, status.muted_source()),
            |_| {},
        );

        rail
    }

    /// Updates the status slots and returns damage from any changed geometry.
    pub fn update_status(
        &mut self,
        values: [Option<Indicator>; 10],
        (layout, muted_source): (Option<status::LayoutLabel>, Option<u32>),
        mut dirty: impl FnMut(usize),
    ) -> Option<Rect> {
        let end = self.widgets.len() - 1;
        // The first status cell is reserved for the ZeroTier service.
        let start = end - status::SLOTS + 1;
        let (chevron, icons) = values.split_last().expect("status includes a chevron");
        self.mic_source = muted_source;
        let mic = muted_source.map(|_| {
            Kind::Status(Indicator {
                icon: stilra_raster::IconKind::MicrophoneOff,
                available: true,
                badge: None,
                percent: None,
            })
        });
        let mut visible = chevron
            .map(Kind::Status)
            .into_iter()
            .chain(layout.map(Kind::Layout))
            .chain(mic)
            .chain(icons.iter().rev().flatten().copied().map(Kind::Status));
        let mut visibility_changed = false;

        for index in (start..end).rev() {
            let widget = &mut self.widgets[index];
            let kind = visible.next().unwrap_or(Kind::Hidden);

            if widget.kind == kind {
                continue;
            }

            visibility_changed |= widget.kind.invisible() != kind.invisible();
            widget.kind = kind;

            if kind.invisible() {
                self.forget_pointer(index);
                self.focus.forget(index);
            }

            dirty(index + 1);
        }

        visibility_changed
            .then(|| self.layout_indicators())
            .flatten()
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
        desktop: &crate::session::desktop::Desktop,
        dirty: &mut [bool],
    ) {
        let start = self.dock_start();
        if let Some(index) = self.focus.current().filter(|index| *index < start) {
            let number = self.plan.numbers[index];
            let next = numbers
                .iter()
                .position(|n| *n == number)
                .filter(|i| !self.widgets[*i].invisible());
            self.focus.set(next);
        }

        for (index, widget) in self.widgets.iter_mut().enumerate() {
            let (before, after, next) = match widget.kind {
                Kind::Cell(_) => (
                    self.plan.numbers[index],
                    numbers[index],
                    Kind::Cell(desktop.workspace_on(self.plan.output, numbers[index] - 1)),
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

    pub fn pointer_hit(&self, x: i32, y: i32) -> PointerHit<usize> {
        self.hit(x, y).map_or(PointerHit::None, PointerHit::Action)
    }

    pub fn forget_pointer(&mut self, index: usize) {
        if self.pointer.hovered() == Some(index)
            || self.pointer.amount(index, self.pointer_sample) > 0.
        {
            self.pointer = Default::default();
        }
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
        self.overflow || self.kind.invisible() || self.rect.is_empty()
    }

    pub fn paint_bounds(&self) -> Rect {
        match self.kind {
            Kind::Hidden => return Rect::default(),
            Kind::Status(_) | Kind::Layout(_) | Kind::Tray(_) | Kind::ZeroTier { .. }
                if self.rect.is_empty() =>
            {
                return Rect::default();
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
