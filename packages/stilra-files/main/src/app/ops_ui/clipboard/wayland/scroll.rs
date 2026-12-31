use super::*;

const EDGE: i32 = 24;

pub(super) trait DragScrollImpl {
    fn edge_scroll(&self, at: (i32, i32)) -> i32;
    fn pin_target(&self, at: (i32, i32)) -> Option<target::Target>;
}

impl DragScrollImpl for files_app_state::App<App> {
    /// Rows the list scrolls by while a drag rests near its top or bottom edge.
    fn edge_scroll(&self, at: (i32, i32)) -> i32 {
        let list = self.layout.list.area();

        if self.network.open() || !list.contains(at.0, at.1) || self.navigation.pending.is_some() {
            return 0;
        }

        let max = self.layout.max_scroll(self.list.entries.visible().len());

        let step = if at.1 < list.y + EDGE {
            -12
        } else if at.1 >= list.bottom() - EDGE {
            12
        } else {
            0
        };

        (self.list.scroll + step).clamp(0, max) - self.list.scroll
    }

    /// A folder dragged out of this window over a Bookmarks edge: dropping pins it.
    fn pin_target(&self, at: (i32, i32)) -> Option<target::Target> {
        let folder = self
            .wayland_clipboard
            .as_ref()?
            .drag
            .as_ref()?
            .folder
            .clone()?;
        let index = self.bookmark_pin_at(&folder, at)?;

        Some(target::Target::pin(self.layout.sidebar, folder, index))
    }
}
