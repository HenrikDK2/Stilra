use std::{ffi::OsStr, path::Path};

use stilra_sys::time::monotonic_ns;

use super::*;
use crate::app::navigation::Direction;

const SPRING_NS: u64 = 1_000_000_000;
const SCROLL_NS: u64 = 32_000_000;

pub(super) struct Target {
    pub area: Rect,
    pub folder: PathBuf,
    spring_due: Option<u64>,
    drive: bool,
    /// Bookmarks insertion index: the drop pins `folder` instead of copying.
    pub pin: Option<usize>,
}

impl Target {
    pub(super) fn pin(area: Rect, folder: PathBuf, index: usize) -> Self {
        Self {
            area,
            folder,
            spring_due: None,
            drive: false,
            pin: Some(index),
        }
    }
}

struct Hit<'a> {
    area: Rect,
    parent: &'a Path,
    child: Option<&'a OsStr>,
    drive: bool,
    spring: bool,
}

fn list_or_chrome_drop_hit<'a>(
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
                    return Some(Hit {
                        area: cell.intersection(list),
                        parent: current,
                        child: Some(entries.name(id)?),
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

    pub(in crate::app) fn drop_highlight(&self) -> Option<Rect> {
        let hover = self.wayland_clipboard.as_ref()?.hover.as_ref()?;
        events::action(&hover.offer)?;

        Some(hover.target.as_ref()?.area)
    }

    pub(in crate::app) fn update_drop_action(&mut self) {
        let Some(clipboard) = &self.wayland_clipboard else {
            return;
        };

        let Some(hover) = &clipboard.hover else {
            return;
        };

        let at = hover.at;
        let (target_changed, target) = self.next_target(hover);

        let active = if target_changed {
            target.as_ref()
        } else {
            hover.target.as_ref()
        };
        let origin = clipboard.drag.as_ref();
        let ctrl = self.input.mods.ctrl();
        let shift = self.input.mods.shift();
        let preferred = active.map_or(DndAction::empty(), |target| {
            if files_ops::places::in_trash(&target.folder) && target.pin.is_none() {
                DndAction::Move
            } else if ctrl && shift && origin.is_some() {
                DndAction::Ask
            } else if target.drive || target.pin.is_some() || ctrl {
                DndAction::Copy
            } else if shift
                || self
                    .mounts
                    .device(&target.folder)
                    .zip(origin.and_then(|drag| drag.device))
                    .is_some_and(|(target, source)| target == source)
            {
                DndAction::Move
            } else {
                DndAction::Copy
            }
        });
        let accepted = active.is_some();

        let into_trash = active.is_some_and(|target| files_ops::places::in_trash(&target.folder));
        let actions = if active.is_some_and(|target| !target.drive && target.pin.is_none())
            && preferred != DndAction::Ask
            && !into_trash
        {
            ACTIONS
        } else {
            preferred
        };
        let scroll = self.edge_scroll(at);
        let hover = self
            .wayland_clipboard
            .as_mut()
            .unwrap()
            .hover
            .as_mut()
            .unwrap();

        if target_changed {
            for target in [hover.target.as_ref(), target.as_ref()]
                .into_iter()
                .flatten()
            {
                self.damage.add(target.area);
            }

            hover.target = target;
        }

        if hover.accepted != Some(accepted) {
            hover
                .offer
                .accept(hover.serial, accepted.then(|| URI_LIST.into()));
            hover.accepted = Some(accepted);
        }

        if hover.actions != Some((actions, preferred)) {
            hover.offer.set_actions(actions, preferred);
            hover.actions = Some((actions, preferred));
        }

        if scroll != 0 && events::has(&hover.offer, URI_LIST) {
            hover
                .scroll_due
                .get_or_insert_with(|| monotonic_ns() + scaled(SCROLL_NS));
        } else {
            hover.scroll_due = None;
        }

        self.show_pin_gap();
    }

    /// Opens the Bookmarks gap while a pin target is hovered, closes it otherwise.
    fn show_pin_gap(&mut self) {
        let pin = self
            .wayland_clipboard
            .as_ref()
            .and_then(|clipboard| clipboard.hover.as_ref()?.target.as_ref())
            .and_then(|target| {
                let name = target.folder.file_name()?.to_string_lossy().into_owned();

                Some((target.pin?, name))
            });

        self.set_bookmark_gap(
            pin.as_ref()
                .map(|(slot, name)| ((*slot, None), name.as_str())),
        );
    }

    /// Whether the drop target under the pointer changed, and the new one.
    fn next_target(&self, hover: &Hover) -> (bool, Option<Target>) {
        if self.drag_escaped() || self.network.open() {
            return (hover.target.is_some(), None);
        }

        let at = hover.at;
        let pin = self.pin_target(at);
        let hit = self
            .drop_hit(at)
            .filter(|_| pin.is_none() && events::has(&hover.offer, URI_LIST));
        let key = pin
            .as_ref()
            .map(|pin| (pin.area, pin.pin))
            .or(hit.as_ref().map(|hit| (hit.area, None)));
        let target_changed = key
            != hover
                .target
                .as_ref()
                .map(|target| (target.area, target.pin));

        let target = if target_changed && pin.is_some() {
            pin
        } else if target_changed {
            hit.and_then(|hit| {
                let folder = hit
                    .child
                    .map_or_else(|| hit.parent.to_owned(), |name| hit.parent.join(name));

                if self
                    .wayland_clipboard
                    .as_ref()
                    .and_then(|clipboard| clipboard.drag.as_ref())
                    .as_ref()
                    .is_some_and(|drag| drag.paths.iter().any(|path| folder.starts_with(path)))
                {
                    return None;
                }

                // Only Trash itself takes drops, not its contents.
                let trash = files_ops::places::is_trash(&folder);
                (trash || !files_ops::places::in_trash(&folder)).then_some(())?;

                Some(Target {
                    area: hit.area,
                    folder,
                    spring_due: (hit.spring && !trash).then(|| monotonic_ns() + scaled(SPRING_NS)),
                    drive: hit.drive,
                    pin: None,
                })
            })
        } else {
            None
        };

        (target_changed, target)
    }

    pub(in crate::app) fn leave_drop(&mut self) {
        if let Some(hover) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.hover.take())
        {
            if let Some(target) = hover.target {
                self.damage.add(target.area);
            }

            hover.offer.destroy();
        }

        self.set_bookmark_gap(None);
    }

    pub(in crate::app) fn drop_layout_changed(&mut self) {
        if let Some(hover) = self
            .wayland_clipboard
            .as_mut()
            .and_then(|clipboard| clipboard.hover.as_mut())
        {
            if let Some(target) = hover.target.take() {
                self.damage.add(target.area);
            }

            self.update_drop_action();
        }
    }

    pub(in crate::app) fn drag_deadline(&mut self, now: u64) -> Option<u64> {
        let gap = self.sidebar.edits.gap.deadline(now);

        let marquee = self.marquee_deadline(now);

        [self.hover_deadline(now), gap, marquee]
            .into_iter()
            .flatten()
            .min()
    }

    fn hover_deadline(&mut self, now: u64) -> Option<u64> {
        let hover = self.wayland_clipboard.as_ref()?.hover.as_ref()?;

        if hover.scroll_due.is_some_and(|due| now >= due) {
            let step = self.edge_scroll(hover.at);
            self.list.scroll += step;

            if step != 0 {
                self.damage.add(self.layout.list.area());
            }

            self.wayland_clipboard.as_mut()?.hover.as_mut()?.scroll_due = None;
            self.update_drop_action();
        }

        let hover = self.wayland_clipboard.as_mut()?.hover.as_mut()?;

        if let Some(target) = &mut hover.target
            && events::action(&hover.offer).is_some()
            && target.spring_due.is_some_and(|due| now >= due)
        {
            target.spring_due = None;
            let folder = target.folder.clone();

            if folder != self.current() {
                self.navigate(folder, Direction::Visit);
            }
        }

        let hover = self.wayland_clipboard.as_ref()?.hover.as_ref()?;
        let spring = events::action(&hover.offer).and_then(|_| hover.target.as_ref()?.spring_due);

        [spring, hover.scroll_due].into_iter().flatten().min()
    }
}

fn scaled(ns: u64) -> u64 {
    ns * u64::from(stilra_os::time::scale())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{grid::Grid, layout::Layout};
    use files_core::{Entries, Kind, Sort};
    use stilra_app::wl::Size;

    fn sample_layout(grid: bool) -> Layout {
        let mut g = Grid::default();
        g.active = grid;
        Layout::initial(
            Size {
                width: 900,
                height: 400,
            },
            200,
            g,
            None,
            None,
        )
    }

    #[test]
    fn list_drop_targets_root_on_files_non_name_columns_and_column_header() {
        let layout = sample_layout(false);
        let mut entries = Entries::default();
        entries.push("docs".as_ref(), Kind::Directory).unwrap();
        entries.push("notes.txt".as_ref(), Kind::File).unwrap();
        entries.view(Sort::default(), false, "");
        let current = Path::new("/home/test");
        let list = layout.list.area();

        // Directory row: Name column targets the subfolder; Size/Modified/Type target root.
        let dir_cell = layout.list.cell(0, 0);
        let fields = layout.fields(dir_cell);
        let on_name =
            list_or_chrome_drop_hit(layout, &entries, 0, false, current, fields[0].center())
                .expect("name column hit");
        assert_eq!(on_name.parent, current);
        assert_eq!(on_name.child, Some(OsStr::new("docs")));
        assert_eq!(on_name.area, dir_cell.intersection(list));
        assert!(on_name.spring);

        for other_col in &fields[1..] {
            let hit =
                list_or_chrome_drop_hit(layout, &entries, 0, false, current, other_col.center())
                    .expect("non-name column hit");
            assert_eq!(hit.parent, current);
            assert_eq!(hit.child, None);
            assert_eq!(hit.area, list);
            assert!(!hit.spring);
        }

        // File row targets current folder root instead of None.
        let file_cell = layout.list.cell(1, 0);
        let on_file = list_or_chrome_drop_hit(
            layout,
            &entries,
            0,
            false,
            current,
            layout.fields(file_cell)[0].center(),
        )
        .expect("file row drops into current folder");
        assert_eq!(on_file.parent, current);
        assert_eq!(on_file.child, None);
        assert_eq!(on_file.area, list);
        assert!(!on_file.spring);

        // Column header bar targets current folder root and highlights list.
        let on_columns =
            list_or_chrome_drop_hit(layout, &entries, 0, false, current, layout.columns.center())
                .expect("column header drops into current folder");
        assert_eq!(on_columns.parent, current);
        assert_eq!(on_columns.child, None);
        assert_eq!(on_columns.area, list);
        assert!(!on_columns.spring);
    }

    #[test]
    fn grid_drop_targets_subfolder_anywhere_on_dir_tile_and_root_on_file_tile() {
        let layout = sample_layout(true);
        let mut entries = Entries::default();
        entries.push("docs".as_ref(), Kind::Directory).unwrap();
        entries.push("notes.txt".as_ref(), Kind::File).unwrap();
        entries.view(Sort::default(), false, "");
        let current = Path::new("/home/test");

        let dir_cell = layout.list.cell(0, 0);
        let hit = list_or_chrome_drop_hit(layout, &entries, 0, true, current, dir_cell.center())
            .expect("grid dir tile hit");
        assert_eq!(hit.child, Some(OsStr::new("docs")));
        assert!(hit.spring);

        let file_cell = layout.list.cell(1, 0);
        let hit = list_or_chrome_drop_hit(layout, &entries, 0, true, current, file_cell.center())
            .expect("grid file tile drops into root");
        assert_eq!(hit.child, None);
        assert_eq!(hit.area, layout.list.area());
    }

    #[test]
    fn list_view_scroll_range_adds_two_trailing_rows_when_full() {
        let list_layout = sample_layout(false);
        let row_h = list_layout.list.cell(0, 0).height;
        assert_eq!(list_layout.max_scroll(0), 0);
        assert_eq!(list_layout.max_scroll(2), 0);

        let many = 30;
        let base = list_layout.list.max_scroll(many);
        assert_eq!(list_layout.max_scroll(many), base + 2 * row_h);

        let grid_layout = sample_layout(true);
        assert_eq!(
            grid_layout.max_scroll(many),
            grid_layout.list.max_scroll(many)
        );
    }
}
