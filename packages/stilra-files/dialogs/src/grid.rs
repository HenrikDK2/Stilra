use files_ops::thumb::{Limits, Scope};
use stilra_app::ui::{
    IconKind, Rect, ViewportGrid,
    widgets::{GridView, Segmented},
};

pub const DEFAULT_STEP: usize = 2;
pub const ZOOM_KEYS: [&str; 2] = ["list-size", "grid-size"];
macro_rules! zoom_steps {
    ($($step:literal),+) => { ([$($step),+], [$(stringify!($step)),+]) };
}
const LIST: ([i32; 4], [&str; 4]) = zoom_steps!(34, 38, 42, 52);
const GRID: ([i32; 4], [&str; 4]) = zoom_steps!(96, 144, 192, 224);
pub const ZOOM_VALUES: [[&str; 4]; 2] = [LIST.1, GRID.1];
const GRID_SIZES: [i32; 4] = GRID.0;
const LIST_ROWS: [i32; 4] = LIST.0;
pub const GRID_ICONS: [i32; 4] = [48, 64, 96, 128];
const LIST_ICONS: [i32; 4] = [20, 24, 28, 36];

#[derive(Clone, Copy)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Clone, Copy)]
pub struct Grid {
    pub active: bool,
    pub steps: [usize; 2],
    configured_sizes: [bool; 2],
    pub limits: Limits,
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

    pub fn icon_size(self) -> i32 {
        GRID_ICONS[self.steps[1]]
    }

    pub fn size(self) -> (i32, i32) {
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
}
