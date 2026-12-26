use std::{ffi::OsStr, path::Path};

use crate::app::App;
use stilra_app::ui::Rect;

pub(super) struct Hit<'a> {
    pub area: Rect,
    pub parent: &'a Path,
    pub child: Option<&'a OsStr>,
    pub drive: bool,
    pub spring: bool,
}

pub(super) fn list_or_chrome_drop_hit<'a>(
    layout: crate::app::layout::Layout,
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

impl App {
    pub(super) fn drop_hit(&self, at: (i32, i32)) -> Option<Hit<'_>> {
        if self.ops.overlays_list() || self.menu.is_some() || self.flash.open() {
            return None;
        }

        if let Some(hit) = list_or_chrome_drop_hit(
            self.layout,
            &self.list.entries,
            self.list.scroll,
            self.settings.grid.active,
            self.current(),
            at,
        ) {
            return Some(hit);
        }

        if self.layout.sidebar.contains(at.0, at.1) {
            let (area, parent, drive) = self.sidebar.drop_target(self.layout.sidebar, at)?;
            return Some(Hit {
                area,
                parent,
                child: None,
                drive,
                spring: parent != self.current(),
            });
        }

        if self.filter.query.is_none() {
            if let Some((area, parent)) = self.pathbar.drop_target(at.0, at.1) {
                return Some(Hit {
                    area,
                    parent,
                    child: None,
                    drive: false,
                    spring: parent != self.current(),
                });
            }

            if self.pathbar.edit.is_none() && self.layout.path.contains(at.0, at.1) {
                return Some(Hit {
                    area: self.layout.list.area(),
                    parent: self.current(),
                    child: None,
                    drive: false,
                    spring: false,
                });
            }
        }

        None
    }
}
