mod expand;
mod paint;
mod thumbnails;

pub(super) use thumbnails::{Thumbnails, companion_program};

use files_ops::thumb::{Limits, Scope};
use stilra_app::ui::{
    IconKind, Rect, ViewportGrid,
    widgets::{GridView, Segmented},
};

use stilra_sys::time::monotonic_ns;

use super::{App, theme::Animations};

const DEFAULT_STEP: usize = 2;
const ZOOM_KEYS: [&str; 2] = ["list-size", "grid-size"];
macro_rules! zoom_steps {
    ($($step:literal),+) => { ([$($step),+], [$(stringify!($step)),+]) };
}
const LIST: ([i32; 4], [&str; 4]) = zoom_steps!(34, 38, 42, 52);
const GRID: ([i32; 4], [&str; 4]) = zoom_steps!(96, 144, 192, 224);
const ZOOM_VALUES: [[&str; 4]; 2] = [LIST.1, GRID.1];
const GRID_SIZES: [i32; 4] = GRID.0;
const LIST_ROWS: [i32; 4] = LIST.0;
const GRID_ICONS: [i32; 4] = [48, 64, 96, 128];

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
    configured_sizes: [bool; 2],
    pub(super) limits: Limits,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            active: false,
            steps: [DEFAULT_STEP; 2],
            configured_sizes: [false; 2],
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
            ("list-size" | "grid-size", _) => {
                let grid = key == "grid-size";
                let mode = usize::from(grid);
                let sizes = if grid { GRID_SIZES } else { LIST_ROWS };
                let Some(step) = value
                    .parse::<i32>()
                    .ok()
                    .and_then(|size| sizes.iter().position(|&candidate| candidate == size))
                else {
                    return false;
                };

                self.steps[mode] = step;
                self.configured_sizes[mode] = true;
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
        let sizes = self.steps.iter_mut().zip(self.configured_sizes);

        for ((current, configured), saved) in sizes.zip(steps) {
            if !configured && let Some(step) = saved.filter(|&step| step < GRID_ICONS.len()) {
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
    pub fn reset_thumbnails(&mut self) {
        self.thumbnails.reset();
        self.damage.add(self.layout.list.area());
    }

    pub fn set_grid(&mut self, active: bool) {
        if self.settings.grid.active != active {
            self.settings.grid.active = active;
            self.instance
                .remember("view", if active { "grid" } else { "list" });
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
        self.instance
            .remember(ZOOM_KEYS[mode], ZOOM_VALUES[mode][step]);
        let previous = self.layout.list;
        let count = self.list.entries.visible().len();
        let top = previous.visible(count, self.list.scroll).start;
        self.layout.list = grid.viewport(self.layout.items);
        self.layout.list_icon_size = grid.list_icon_size();
        let viewport = self.layout.list;
        self.list.scroll =
            (viewport.cell(top, 0).y - viewport.area().y).clamp(0, self.layout.max_scroll(count));
        let (x, y) = self.input.position();
        self.list.hovered = self.list.hit(self.layout, x, y);
        self.damage.add(previous.area().union(viewport.area()));
    }

    fn grid_changed(&mut self) {
        self.reset_thumbnails();
        self.list.scroll = 0;
        self.list.hovered = None;
        self.relayout();

        if let Some(cursor) = self.list.cursor {
            self.list.scroll = self
                .layout
                .list
                .reveal(cursor, self.list.scroll)
                .clamp(0, self.layout.max_scroll(self.list.entries.visible().len()));
        }
    }
}

#[test]
fn every_zoom_step_round_trips() {
    for (mode, values) in ZOOM_VALUES.iter().enumerate() {
        for (step, value) in values.iter().enumerate() {
            let mut grid = Grid::default();
            assert!(grid.setting(ZOOM_KEYS[mode], value));
            assert_eq!(grid.steps[mode], step);
            let mut saved = Grid::default();
            saved.apply_zoom(grid.steps.map(Some));
            assert_eq!(saved.steps, grid.steps);
        }
    }
    assert!(
        !include_str!("grid.rs")
            .split("#[test]")
            .next()
            .unwrap()
            .contains("[\"34\", \"38\"")
    );
}
