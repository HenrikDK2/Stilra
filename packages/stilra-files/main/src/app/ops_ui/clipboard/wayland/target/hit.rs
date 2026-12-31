pub(super) use files_ops_ui::{Hit, list_or_chrome_drop_hit};

use crate::app::App;

pub(super) trait DropHitImpl {
    fn drop_hit(&self, at: (i32, i32)) -> Option<Hit<'_>>;
}

impl DropHitImpl for files_app_state::App<App> {
    fn drop_hit(&self, at: (i32, i32)) -> Option<Hit<'_>> {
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
