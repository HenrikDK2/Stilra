mod colors;
mod overflow;
pub use colors::Colors;
use overflow::TILE_PITCH;

use crate::{dock::AppSlot, providers::*};
use stilra_ui::{
    Rect,
    interact::{Focus, Interact},
};

/// Top of the switcher, and the pill size and pitch (design px).
const CELL_TOP: i32 = 12;
const CELL_PITCH: i32 = 30;
const CELL_SIZE: (i32, i32) = (40, 24);

/// What the rail's variable sections show; a different plan rebuilds the rail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Workspace numbers (1..=10) of the switcher pills.
    pub numbers: Vec<usize>,
    pub apps: Vec<AppSlot>,
}

#[derive(Clone, Copy)]
pub enum Kind {
    /// A switcher pill; its workspace number is `Rail::plan.numbers[index]`.
    Cell(Workspace),
    /// An app tile; its app is `Rail::plan.apps[index - numbers.len()]`.
    Dock(AppWindows),
    /// LIVE chip with its session count; 0 hides it.
    Live(u16),
    Status(Indicator),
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
    pub caption: Option<String>,
    /// An app tile that does not fit above the status group.
    pub overflow: bool,
}

pub struct Rail {
    pub widgets: Vec<Widget>,
    pub status: Rect,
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
                caption: None,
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

        // Hidden until a capture session exists; `live/rail.rs` places it above the status group.
        add(rect(9, 0, 54, 44), Kind::Live(0));
        let base = h - 377;
        let group = rect(9, base, 54, 287);

        for i in 0..10 {
            add(rect(15, base + 3 + i * 28, 42, 28), Kind::Hidden)
        }

        add(rect(9, h - 82, 54, 70), Kind::Clock);
        let mut rail = Self {
            widgets,
            status: group,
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

        rail.update_status(status.indicators(), status.track_title(), |_| {});

        rail
    }

    pub fn update_status(
        &mut self,
        values: [Option<Indicator>; 10],
        title: &str,
        mut dirty: impl FnMut(usize),
    ) {
        let end = self.widgets.len() - 1;
        // Bound the rail label independently of the complete MPRIS metadata.
        let short = title.char_indices().nth(6).map(|(end, _)| &title[..end]);
        let prefix = short.unwrap_or(title);
        let suffix = if short.is_some() { "…" } else { "" };
        let start = end - values.len();
        let first = end - values.iter().flatten().count();
        // The chevron is always present. Changing the first visible row also
        // moves the rounded top of the shared status background.
        let top = self.widgets[first].rect.y - 3;

        if self.status.y != top {
            for (index, widget) in self.widgets[start..end].iter().enumerate() {
                if widget.rect.y == self.status.y + 3 || start + index == first {
                    dirty(start + index + 1);
                }
            }

            self.status.height += self.status.y - top;
            self.status.y = top;
        }

        let mut visible = values.into_iter().flatten().rev();

        for index in (start..end).rev() {
            let widget = &mut self.widgets[index];
            let value = visible.next();
            let media = value.is_some_and(|item| {
                matches!(
                    item.icon,
                    stilra_raster::IconKind::Play | stilra_raster::IconKind::Pause
                )
            });

            match (widget.kind, value) {
                (Kind::Hidden, None) => continue,
                (Kind::Status(old), Some(new))
                    if old == new
                        && (!media
                            || widget.caption.as_deref().unwrap_or("").strip_suffix(suffix)
                                == Some(prefix)) =>
                {
                    continue;
                }

                _ => {}
            }

            widget.kind = value.map_or(Kind::Hidden, Kind::Status);
            widget.caption = value.and_then(|indicator| match indicator.icon {
                _ if media && !prefix.is_empty() => Some(format!("{prefix}{suffix}")),
                _ if indicator.percent.is_some() => {
                    indicator.percent.map(|level| format!("{level}%"))
                }
                stilra_raster::IconKind::Battery { level, .. } => Some(format!("{level}%")),
                _ => indicator.badge.map(|count| count.to_string()),
            });

            if value.is_none() {
                self.pointer.forget(index);
                self.focus.forget(index);
            }

            dirty(index + 1);
        }

        // The chip follows the status group's top edge, and the dock fits above both;
        // moving either repaints everything.
        let moved = self.reposition_live();

        if self.fit_dock() || moved {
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
    pub fn app_at(&self, index: usize) -> Option<&AppSlot> {
        self.plan.apps.get(index.checked_sub(self.dock_start())?)
    }

    /// Refreshes workspace states and window marks of an unchanged plan.
    pub fn update_desktop(&mut self, desktop: &crate::desktop::Desktop, dirty: &mut [bool]) {
        let start = self.dock_start();

        for (index, widget) in self.widgets.iter_mut().enumerate() {
            let next = match widget.kind {
                Kind::Cell(old) => {
                    let new = desktop.workspace(self.plan.numbers[index] - 1);

                    if old == new {
                        continue;
                    }

                    Kind::Cell(new)
                }
                Kind::Dock(old) => {
                    let new = desktop.windows_matching(&self.plan.apps[index - start].ids);

                    if old == new {
                        continue;
                    }

                    Kind::Dock(new)
                }
                _ => continue,
            };

            widget.kind = next;
            dirty[index + 1] = true;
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
        self.overflow || self.kind.invisible()
    }

    pub fn paint_bounds(&self) -> Rect {
        if matches!(self.kind, Kind::Status(_) | Kind::Hidden) {
            return self.rect.inset(-7);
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
