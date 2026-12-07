mod paint;
mod thumbnails;

pub(super) use thumbnails::Thumbnails;

use files_ops::thumb::{Limits, Scope};
use stilra_app::ui::{
    IconKind, Rect, ViewportGrid,
    widgets::{GridView, Segmented},
};

use stilra_sys::time::monotonic_ns;

use super::{App, theme::Animations};

const DEFAULT_STEP: usize = 2;
const GRID_ZOOM_VALUES: [i32; 4] = [96, 144, 192, 224];
const GRID_ICONS: [i32; 4] = [48, 64, 96, 128];
const LIST_ROWS: [i32; 4] = [34, 38, 42, 52];
const LIST_ICONS: [i32; 4] = [20, 24, 28, 36];

#[derive(Clone, Copy)]
pub(super) enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub active: bool,
    steps: [usize; 2],
    limits: Limits,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            active: false,
            steps: [DEFAULT_STEP; 2],
            limits: Limits::default(),
        }
    }
}

impl Grid {
    pub fn view_toggle(self) -> Segmented<[IconKind; 2]> {
        Segmented::icons(
            [IconKind::List, IconKind::GridLauncher],
            usize::from(self.active),
        )
    }

    pub fn setting(&mut self, key: &str, value: &str) -> bool {
        match (key, value) {
            ("view", "list") => self.active = false,
            ("view", "grid") => self.active = true,
            ("grid-size", _) => {
                let Some(step) = value
                    .parse::<i32>()
                    .ok()
                    .and_then(|size| GRID_ZOOM_VALUES.iter().position(|&step| step == size))
                else {
                    return false;
                };
                self.steps[1] = step;
            }
            ("thumbnails", "none") => self.limits.scope = Scope::None,
            ("thumbnails", "local") => self.limits.scope = Scope::Local,
            ("thumbnails", "all") => self.limits.scope = Scope::All,
            ("thumbnail-max", _) => return quantity(value, "MB", &mut self.limits.bytes),
            ("thumbnail-cache", _) => return quantity(value, "MB", &mut self.limits.disk),
            ("thumbnail-pixels", _) => {
                let mut pixels = 0;

                if !quantity(value, "MP", &mut pixels) {
                    return false;
                }

                self.limits.pixels = pixels as usize;
            }
            _ => return false,
        }

        true
    }

    pub fn viewport(self, area: Rect) -> ViewportGrid {
        if !self.active {
            return ViewportGrid::in_rect(area).row_height(LIST_ROWS[self.steps[0]]);
        }

        GridView::geometry(area, self.size())
    }

    pub fn apply_zoom(&mut self, steps: [Option<usize>; 2]) {
        for (current, saved) in self.steps.iter_mut().zip(steps) {
            if let Some(step) = saved.filter(|&step| step < GRID_ICONS.len()) {
                *current = step;
            }
        }
    }

    pub fn list_icon_size(self) -> i32 {
        LIST_ICONS[self.steps[0]]
    }

    fn icon_size(self) -> i32 {
        GRID_ICONS[self.steps[1]]
    }

    fn size(self) -> (i32, i32) {
        if self.active {
            (self.icon_size() + 16, self.icon_size() + 8)
        } else {
            (self.list_icon_size(), self.list_icon_size())
        }
    }
}

fn quantity(value: &str, suffix: &str, output: &mut u64) -> bool {
    let Some(value) = value
        .strip_suffix(suffix)
        .unwrap_or(value)
        .trim()
        .parse::<u64>()
        .ok()
        .and_then(|amount| amount.checked_mul(1_000_000))
    else {
        return false;
    };
    *output = value;

    true
}

impl App {
    pub fn set_grid(&mut self, active: bool) {
        if self.settings.grid.active != active {
            self.settings.grid.active = active;
            self.view_toggle.select(
                usize::from(active),
                monotonic_ns(),
                self.settings.animations == Animations::On,
            );
            self.grid_changed();
        }
    }

    pub fn zoom_items(&mut self, zoom: Zoom) {
        let grid = &mut self.settings.grid;
        let mode = usize::from(grid.active);
        let current = grid.steps[mode];

        let step = match zoom {
            Zoom::In => (current + 1).min(GRID_ICONS.len() - 1),
            Zoom::Out => current.saturating_sub(1),
            Zoom::Reset => DEFAULT_STEP,
        };

        if current == step {
            return;
        }

        grid.steps[mode] = step;
        self.instance.remember_zoom(mode, step);
        let previous = self.layout.list;
        let count = self.list.entries.visible().len();
        let top = previous.visible(count, self.list.scroll).start;
        self.layout.list = grid.viewport(self.layout.items);
        self.layout.list_icon_size = grid.list_icon_size();
        let viewport = self.layout.list;
        self.list.scroll =
            (viewport.cell(top, 0).y - viewport.area().y).clamp(0, viewport.max_scroll(count));
        self.input.scroll_rest = 0.0;
        let (x, y) = self.input.position();
        self.list.hovered = self.list.hit(self.layout, x, y);
        self.reset_thumbnails();
        self.damage.add(previous.area().union(viewport.area()));
    }

    fn grid_changed(&mut self) {
        self.reset_thumbnails();
        self.list.scroll = 0;
        self.list.hovered = None;
        self.relayout();

        if let Some(cursor) = self.list.cursor {
            self.list.scroll = self.layout.list.reveal(cursor, self.list.scroll).clamp(
                0,
                self.layout
                    .list
                    .max_scroll(self.list.entries.visible().len()),
            );
        }
    }
}
