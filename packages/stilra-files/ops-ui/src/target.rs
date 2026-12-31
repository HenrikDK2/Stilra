#[cfg(test)]
mod tests;

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use files_dialogs::layout::Layout;
use stilra_app::ui::Rect;

pub const SPRING_NS: u64 = 1_000_000_000;
pub const SCROLL_NS: u64 = 32_000_000;

pub struct Hit<'a> {
    pub area: Rect,
    pub parent: &'a Path,
    pub child: Option<&'a OsStr>,
    pub drive: bool,
    pub spring: bool,
}

pub struct Target {
    pub area: Rect,
    pub folder: PathBuf,
    pub spring_due: Option<u64>,
    pub drive: bool,
    /// Bookmarks insertion index: the drop pins `folder` instead of copying.
    pub pin: Option<usize>,
}

impl Target {
    pub fn matches_hit(&self, hit: &Hit<'_>) -> bool {
        self.drive == hit.drive
            && match hit.child {
                Some(name) => {
                    self.folder.parent() == Some(hit.parent)
                        && self.folder.file_name() == Some(name)
                }
                None => self.folder == hit.parent,
            }
    }

    pub fn pin(area: Rect, folder: PathBuf, index: usize) -> Self {
        Self {
            area,
            folder,
            spring_due: None,
            drive: false,
            pin: Some(index),
        }
    }
}

pub fn list_or_chrome_drop_hit<'a>(
    layout: Layout,
    entries: &'a files_core::Entries,
    scroll: i32,
    grid: bool,
    current: &'a Path,
    at: (i32, i32),
) -> Option<Hit<'a>> {
    let list = layout.list.area();

    if list.contains(at.0, at.1) {
        if let Some(row) = layout.list.hit(at.0, at.1, scroll, entries.visible().len()) {
            let id = entries.visible()[row];
            if entries.kind(id).is_some_and(files_core::Kind::is_directory) {
                let cell = layout.list.cell(row, scroll);
                if grid || layout.fields(cell)[0].contains(at.0, at.1) {
                    let (parent, child) = if let Some(path) = entries.search_path(id) {
                        (path, None)
                    } else {
                        (current, Some(entries.name(id)?))
                    };

                    return Some(Hit {
                        area: cell.intersection(list),
                        parent,
                        child,
                        drive: false,
                        spring: true,
                    });
                }
            }
        }

        return Some(Hit {
            area: list,
            parent: current,
            child: None,
            drive: false,
            spring: false,
        });
    }

    if layout.columns.contains(at.0, at.1) {
        return Some(Hit {
            area: list,
            parent: current,
            child: None,
            drive: false,
            spring: false,
        });
    }

    None
}
