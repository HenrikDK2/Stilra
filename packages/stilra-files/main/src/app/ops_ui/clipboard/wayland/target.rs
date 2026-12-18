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

impl App {
    fn drop_hit(&self, at: (i32, i32)) -> Option<Hit<'_>> {
        if self.ops.overlays_list() || self.menu.is_some() || self.flash.open() {
            return None;
        }

        let list = self.layout.list.area();

        if list.contains(at.0, at.1) {
            if let Some(row) = self.list.hit(self.layout, at.0, at.1) {
                let entries = &self.list.entries;
                let id = entries.visible()[row];

                if !entries.kind(id)?.is_directory() {
                    return None;
                }

                return Some(Hit {
                    area: self
                        .layout
                        .list
                        .cell(row, self.list.scroll)
                        .intersection(list),
                    parent: self.current(),
                    child: Some(entries.name(id)?),
                    drive: false,
                    spring: true,
                });
            }

            return Some(Hit {
                area: list,
                parent: self.current(),
                child: None,
                drive: false,
                spring: false,
            });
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
            let (area, parent) = self.pathbar.drop_target(at.0, at.1)?;
            return Some(Hit {
                area,
                parent,
                child: None,
                drive: false,
                spring: parent != self.current(),
            });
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
