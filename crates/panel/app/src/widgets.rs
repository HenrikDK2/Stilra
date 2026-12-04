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
}
pub struct Rail {
    pub widgets: Vec<Widget>,
    pub status: Rect,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
}
impl Rail {
    pub fn new(
        h: i32,
        config: &Config,
        ws: &impl Workspaces,
        windows: &impl Windows,
        status: &impl Status,
    ) -> Self {
        let mut widgets = Vec::new();
        // Compress vertical spacing on small outputs, retaining every control.
        let min = 225 + config.dock.len() as i32 * 52 + 40 + 295 + 82;
        let y = |v: i32| {
            if h < min {
                (v as i64 * h as i64 / min as i64) as i32
            } else {
                v
            }
        };
        let rect = |x, t, w, height| Rect::new(x, y(t), w, (y(t + height) - y(t)).max(1));
        let mut add = |rect, kind| widgets.push(Widget { rect, kind });
        add(
            rect(7, 12, 58, 26),
            Kind::Mode {
                floating: ws.floating(),
            },
        );
        for i in 0..10 {
            add(
                rect(7 + (i % 2) * 32, 48 + (i / 2) * 32, 26, 26),
                Kind::Cell(ws.workspace(i as usize)),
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
        let base = h.max(min) - 377;
        let group = rect(9, base, 54, 287);
        for (i, indicator) in status.indicators().into_iter().enumerate() {
            add(
                rect(15, base + 5 + i as i32 * 31, 42, 30),
                Kind::Status(indicator),
            )
        }
        add(rect(9, h.max(min) - 82, 54, 70), Kind::Clock);
        Self {
            widgets,
            status: group,
            hover: None,
            focus: None,
        }
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<usize> {
        self.widgets.iter().position(|w| w.rect.contains(x, y))
    }
}
impl Widget {
    pub fn color(&self, t: &Theme) -> u32 {
        match self.kind {
            Kind::Cell(Workspace::Active) => t.active,
            Kind::Cell(Workspace::Occupied) => t.occupied,
            Kind::Cell(Workspace::Empty) => t.empty,
            Kind::Dock(_, AppWindows { focused: true, .. }) => t.soft,
            Kind::Status(..) | Kind::Clock => 0,
            _ => t.card,
        }
    }
}
