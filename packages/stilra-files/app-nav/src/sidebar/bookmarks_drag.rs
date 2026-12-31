use files_app_state::{App, Host};
use files_menu::MenuKind;
use files_navigation::Direction;
use files_sidebar::bookmarks::{Drag, DragSource, Edit};
use stilra_app::wl::{BUTTON_LEFT, PointerEvent};

use super::bookmarks_glue::BookmarksGlueImpl;

pub trait BookmarksDragImpl {
    fn bookmark_pointer(&mut self, event: PointerEvent) -> bool;
    fn cancel_bookmark_drag(&mut self) -> bool;
}

trait Local {
    fn bookmark_press(&mut self, at: (i32, i32)) -> bool;
    fn bookmark_motion(&mut self, at: (i32, i32));
    fn drag_ghost(&self) -> (bool, Option<usize>, String);
    fn bookmark_release(&mut self, at: (i32, i32)) -> bool;
}

impl<D: Host> BookmarksDragImpl for App<D> {
    fn bookmark_pointer(&mut self, event: PointerEvent) -> bool {
        match event {
            PointerEvent::Button {
                pressed,
                button: BUTTON_LEFT,
                x,
                y,
            } => {
                let at = (x as i32, y as i32);
                if pressed {
                    self.bookmark_press(at)
                } else {
                    self.bookmark_release(at)
                }
            }
            PointerEvent::Move { x, y } => {
                self.bookmark_motion((x as i32, y as i32));
                false
            }
            PointerEvent::Leave => {
                self.cancel_bookmark_drag();
                false
            }
            _ => false,
        }
    }

    fn cancel_bookmark_drag(&mut self) -> bool {
        self.close_bookmark_gap();
        self.sidebar.edits.drag.take().is_some()
    }
}

impl<D: Host> Local for App<D> {
    fn bookmark_press(&mut self, at: (i32, i32)) -> bool {
        if self.menu.is_some() || self.ops.overlays_list() {
            return false;
        }

        let area = self.layout.sidebar;
        if self.sidebar.edits.rename.take().is_some() {
            self.damage.add(area);
        }

        let source = if let Some((index, path, available)) = self.sidebar.bookmark_row_at(area, at)
        {
            self.damage.add(area);
            self.input.sidebar_focused = true;
            self.input.sidebar_cursor = index;
            DragSource::Bookmark(path, (!available).then(|| self.seat.serial()))
        } else {
            let Some(row) = self.list.hit(self.layout, at.0, at.1) else {
                return false;
            };
            let entries = &self.list.entries;
            let id = entries.visible()[row];
            if !entries.kind(id).is_some_and(|kind| kind.is_directory()) {
                return false;
            }
            DragSource::Folder(row, id, self.navigation.generation)
        };

        self.sidebar.edits.drag = Some(Drag {
            start: at,
            source,
            moved: false,
        });
        true
    }

    fn bookmark_motion(&mut self, at: (i32, i32)) {
        let Some(drag) = &mut self.sidebar.edits.drag else {
            return;
        };
        drag.moved |= drag.start.0.abs_diff(at.0).max(drag.start.1.abs_diff(at.1)) >= 5;
        if drag.moved {
            let (reorder, source, name) = self.drag_ghost();
            let slot = self.sidebar.insertion(self.layout.sidebar, at, reorder);
            self.set_bookmark_gap(slot.map(|slot| ((slot, source), name.as_str())));
        }
    }

    fn drag_ghost(&self) -> (bool, Option<usize>, String) {
        match self.sidebar.edits.drag.as_ref().map(|drag| &drag.source) {
            Some(DragSource::Bookmark(path, _)) => {
                let index = self
                    .sidebar
                    .bookmarks
                    .iter()
                    .position(|place| place.path == *path);
                let name = index.map_or_else(String::new, |index| {
                    self.sidebar.bookmarks[index].name.clone()
                });
                (true, index, name)
            }
            Some(DragSource::Folder(_, id, _)) => {
                let name = self.list.entries.name(*id);
                (
                    false,
                    None,
                    name.map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                )
            }
            None => (false, None, String::new()),
        }
    }

    fn bookmark_release(&mut self, at: (i32, i32)) -> bool {
        self.bookmark_motion(at);
        let (_, source, _) = self.drag_ghost();
        let Some(drag) = self.sidebar.edits.drag.take() else {
            return false;
        };

        let slot = self.sidebar.edits.gap.slot();
        let folder = match drag.source {
            DragSource::Folder(row, id, generation) if generation == self.navigation.generation => {
                Some((row, id))
            }
            _ => None,
        };

        if !drag.moved {
            let row = folder.and_then(|(row, id)| {
                (self.list.entries.visible().get(row) == Some(&id)).then_some(row)
            });

            if let DragSource::Bookmark(path, press) = drag.source {
                if press.is_some() {
                    let menu = MenuKind::Bookmark {
                        available: false,
                        press_serial: press,
                    };
                    self.show_menu(menu, at, Some(path));
                } else {
                    self.navigate(path, Direction::Visit);
                }
            } else if row.is_some() {
                self.primary_click(drag.start, row);
            }
        } else if let Some(slot) = slot {
            let anchor = self.sidebar.anchor_for(slot, source);
            match drag.source {
                DragSource::Folder(..) => {
                    if let Some(path) =
                        folder.and_then(|(_, id)| self.list.entries.path(self.current(), id))
                    {
                        self.land_bookmark_gap();
                        self.queue_bookmark(Edit::Add(path, anchor));
                    }
                }
                DragSource::Bookmark(path, _) => {
                    if let Some(anchor) = anchor.filter(|anchor| anchor.path != path) {
                        self.land_bookmark_gap();
                        self.queue_bookmark(Edit::Move(path, anchor));
                    }
                }
            }
        }

        if !self.sidebar.edits.gap.landing() {
            self.close_bookmark_gap();
        }
        true
    }
}
