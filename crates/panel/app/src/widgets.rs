use crate::{config::Config, dock::AppIcon, providers::*, theme::Theme};

#[derive(Clone, Copy, Default)]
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

#[derive(Clone, Copy)]
pub enum Kind {
    Mode { floating: bool },
    Cell(Workspace),
    Dock(AppIcon, AppWindows),
    Launcher,
    Status(Indicator),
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
            let caption = match kind {
                Kind::Status(Indicator {
                    badge: Some(count), ..
                }) => Some(count.to_string()),
                Kind::Status(Indicator {
                    icon: shared_raster::IconKind::Battery { level, .. },
                    ..
                }) => Some(format!("{level}%")),
                _ => None,
            };

            widgets.push(Widget {
                rect,
                kind,
                caption,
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

        for (i, indicator) in status.indicators().into_iter().enumerate() {
            add(
                rect(15, base + 5 + i as i32 * 31, 42, 30),
                Kind::Status(indicator),
            )
        }

        add(rect(9, h.max(minimum_height) - 82, 54, 70), Kind::Clock);
        Self {
            widgets,
            status: group,
            separator: rect(18, 214, 36, 1),
            hover: None,
            focus: None,
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.widgets.iter().position(|w| w.rect.contains(x, y))
    }
}

#[derive(Default, PartialEq)]
pub struct Colors {
    pub fill: u32,
    pub text: u32,
    pub icon: u32,
    pub detail: u32,
    pub outline: u32,
}

impl Widget {
    pub fn paint_bounds(&self) -> Rect {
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
