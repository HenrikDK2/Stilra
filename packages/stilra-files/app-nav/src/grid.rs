pub mod expand;
pub mod thumbnails;

pub use files_view::grid::{
    DEFAULT_STEP, GRID_ICONS, Thumbnails, ZOOM_KEYS, ZOOM_VALUES, Zoom, companion_program,
};

use files_app_state::{App, Host};
use files_view::theme::Animations;
use stilra_sys::time::monotonic_ns;

pub trait GridImpl {
    fn set_grid(&mut self, active: bool);
    fn zoom_items(&mut self, zoom: Zoom);
}

trait Local {
    fn grid_changed(&mut self);
}

impl<D: Host> GridImpl for App<D> {
    fn set_grid(&mut self, active: bool) {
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

    fn zoom_items(&mut self, zoom: Zoom) {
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
}

impl<D: Host> Local for App<D> {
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
