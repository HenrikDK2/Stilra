mod paint;
mod thumbnails;

pub(super) use thumbnails::Thumbnails;

use files_ops::thumb::{Limits, Scope};
use stilra_app::ui::{Rect, ViewportGrid};

use super::{App, layout::ROW};

const STEPS: [i32; 3] = [96, 144, 192];
const PADDING: i32 = 8;
const LABEL_HEIGHT: i32 = 50;

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub active: bool,
    step: usize,
    limits: Limits,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            active: false,
            step: 1,
            limits: Limits::default(),
        }
    }
}

impl Grid {
    pub fn setting(&mut self, key: &str, value: &str) -> bool {
        match (key, value) {
            ("view", "list") => self.active = false,
            ("view", "grid") => self.active = true,
            ("grid-size", _) => {
                let Some(step) = value
                    .parse::<i32>()
                    .ok()
                    .and_then(|size| STEPS.iter().position(|&step| step == size))
                else {
                    return false;
                };
                self.step = step;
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
            return ViewportGrid::in_rect(area).row_height(ROW);
        }

        let tile = STEPS[self.step] + 2 * PADDING;
        let columns = (area.width / tile).max(1);
        let height = STEPS[self.step] * 3 / 4 + LABEL_HEIGHT + 2 * PADDING;
        let width = area.width.min(columns * tile);
        let centered = Rect::new(
            area.x + (area.width - width) / 2,
            area.y,
            width,
            area.height,
        );

        ViewportGrid::in_rect(centered)
            .columns(columns)
            .row_height(height)
    }

    fn size(self) -> (i32, i32) {
        if self.active {
            (STEPS[self.step], STEPS[self.step] * 3 / 4)
        } else {
            (24, 24)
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
            self.grid_changed();
        }
    }

    pub fn zoom_grid(&mut self, delta: isize) {
        let grid = &mut self.settings.grid;
        let step = grid.step.saturating_add_signed(delta).min(STEPS.len() - 1);

        if grid.active && step != grid.step {
            grid.step = step;
            self.grid_changed();
        }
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
