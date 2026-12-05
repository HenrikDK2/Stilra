mod colors;
pub use colors::Colors;

use crate::{config::Config, dock::AppIcon, providers::*};
use stilra_ui::{
    Rect,
    interact::{Focus, Interact},
};

/// Index of the first dock widget: dock widget `n` shows `config.dock[n - FIRST_DOCK_WIDGET]`.
pub const FIRST_DOCK_WIDGET: usize = 11;

#[derive(Clone, Copy)]
pub enum Kind {
    Mode {
        floating: bool,
    },
    Cell(Workspace),
    Dock(AppIcon, AppWindows),
    Launcher,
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
}

pub struct Rail {
    pub widgets: Vec<Widget>,
    pub status: Rect,
    pub separator: Rect,
    pub pointer: Interact,
    pub focus: Focus,
    pub live_open: bool,
}

impl Rail {
    pub fn new(
        h: i32,
        config: &Config,
        workspaces: &impl Workspaces,
        windows: &impl Windows,
        status: &impl Status,
    ) -> Self {
        let mut widgets = Vec::new();
        // Compress vertical spacing on small outputs, retaining every control.
        let minimum_height = 225 + config.dock.len() as i32 * 52 + 40 + 295 + 82;
        let y = |v: i32| {
            if h < minimum_height {
                (v as i64 * h as i64 / minimum_height as i64) as i32
            } else {
                v
            }
        };

        let rect = |x, t, w, height| Rect::new(x, y(t), w, (y(t + height) - y(t)).max(1));
        let mut add = |rect, kind| {
            widgets.push(Widget {
                rect,
                kind,
                caption: None,
            });
        };

        add(
            rect(7, 12, 58, 26),
            Kind::Mode {
                floating: workspaces.floating(),
            },
        );

        for i in 0..10 {
            add(
                rect(7 + (i % 2) * 32, 48 + (i / 2) * 32, 26, 26),
                Kind::Cell(workspaces.workspace(i as usize)),
            )
        }

        for (i, id) in config.dock.iter().enumerate() {
            add(
                rect(14, 227 + i as i32 * 52, 44, 44),
                Kind::Dock(AppIcon::from_id(id), windows.windows(id)),
            )
        }

        add(
            rect(14, 227 + config.dock.len() as i32 * 52, 44, 32),
            Kind::Launcher,
        );
        // Hidden until a capture session exists; `live/rail.rs` places it above the status group.
        add(rect(9, 0, 54, 44), Kind::Live(0));
        let base = h.max(minimum_height) - 377;
        let group = rect(9, base, 54, 287);

        for i in 0..10 {
            add(rect(15, base + 3 + i * 28, 42, 28), Kind::Hidden)
        }

        add(rect(9, h.max(minimum_height) - 82, 54, 70), Kind::Clock);
        let mut rail = Self {
            widgets,
            status: group,
            separator: rect(18, 214, 36, 1),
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

        // The chip follows the status group's top edge; moving it repaints everything.
        if self.reposition_live() {
            dirty(0);
        }
    }

    pub fn update_desktop(
        &mut self,
        config: &Config,
        desktop: &crate::desktop::Desktop,
        dirty: &mut [bool],
    ) {
        for (index, widget) in self.widgets.iter_mut().enumerate() {
            let next = match widget.kind {
                Kind::Mode { floating } if floating != desktop.floating() => Kind::Mode {
                    floating: !floating,
                },
                Kind::Cell(old) if old != desktop.workspace(index - 1) => {
                    Kind::Cell(desktop.workspace(index - 1))
                }
                Kind::Dock(icon, old) => {
                    let new = desktop.windows(&config.dock[index - 11]);

                    if old == new {
                        continue;
                    }

                    Kind::Dock(icon, new)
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
            .position(|w| !w.kind.invisible() && w.rect.contains(x, y))
    }
}

impl Widget {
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
