use crate::{config::Config, dock::AppIcon, providers::*, theme::Theme};
use stilra_color::Rgba;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn inset(self, n: i32) -> Self {
        Self::new(self.x + n, self.y + n, self.w - 2 * n, self.h - 2 * n)
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// Index of the first dock widget: dock widget `n` shows `config.dock[n - FIRST_DOCK_WIDGET]`.
pub const FIRST_DOCK_WIDGET: usize = 11;

#[derive(Clone, Copy)]
pub enum Kind {
    Mode { floating: bool },
    Cell(Workspace),
    Dock(AppIcon, AppWindows),
    Launcher,
    Status(Indicator),
    Hidden,
    Clock,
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
    pub hover: Option<usize>,
    pub focus: Option<usize>,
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
            hover: None,
            focus: None,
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

            self.status.h += self.status.y - top;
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
                self.hover = self.hover.filter(|hover| *hover != index);
                self.focus = self.focus.filter(|focus| *focus != index);
            }

            dirty(index + 1);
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
            .position(|w| !matches!(w.kind, Kind::Hidden) && w.rect.contains(x, y))
    }
}

#[derive(Default, PartialEq)]
pub struct Colors {
    pub fill: Rgba,
    pub text: Rgba,
    pub icon: Rgba,
    pub detail: Rgba,
    pub outline: Rgba,
}

impl Widget {
    pub fn paint_bounds(&self) -> Rect {
        if matches!(self.kind, Kind::Status(_) | Kind::Hidden) {
            return self.rect.inset(-7);
        }

        let mut bounds = self.rect.inset(-4);

        if matches!(self.kind, Kind::Dock(..)) {
            // Running indicators sit at the rail edge, outside the app tile.
            bounds.w += bounds.x;
            bounds.x = 0;
        }

        bounds
    }

    pub fn colors(&self, theme: &Theme) -> Colors {
        let mut colors = Colors::default();

        match self.kind {
            Kind::Hidden => {}
            Kind::Mode { .. } => {
                colors.fill = theme.card;
                colors.icon = theme.accent_text;
                colors.text = theme.text2;
            }
            Kind::Cell(state) => match state {
                Workspace::Empty => {
                    colors.fill = theme.empty;
                    colors.text = theme.text3;
                    colors.outline = theme.separator;
                }
                Workspace::Occupied => {
                    colors.fill = theme.occupied;
                    colors.text = theme.text1;
                    colors.detail = theme.text2;
                }
                Workspace::Active => {
                    colors.fill = theme.active;
                    colors.text = theme.ink;
                }
            },
            Kind::Dock(_, windows) => {
                colors.fill = if windows.focused {
                    theme.soft
                } else {
                    theme.card
                };
                colors.icon = if windows.focused {
                    theme.accent
                } else {
                    theme.text2
                };
                colors.detail = theme.text2;
            }
            Kind::Launcher => {
                colors.fill = theme.card;
                colors.icon = theme.text3;
                colors.outline = theme.separator;
            }
            Kind::Status(indicator) => {
                colors.icon = if indicator.available {
                    theme.text1
                } else {
                    theme.text3
                };
                colors.detail = theme.badge;
                colors.text = if indicator.badge.is_some() {
                    theme.ink
                } else {
                    theme.text2
                };
            }
            Kind::Clock => {
                colors.text = theme.text1;
                colors.detail = theme.text2;
            }
        }

        colors
    }
}
