use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use files_app_state::{App, Host};
use files_dialogs::layout::Layout;
use files_menu::MenuKind;

pub trait ContextMenuImpl {
    fn context(&mut self, at: (i32, i32), row: Option<usize>);
}

impl<D: Host> ContextMenuImpl for App<D> {
    fn context(&mut self, (x, y): (i32, i32), row: Option<usize>) {
        if self.bookmark_context((x, y)) {
            return;
        }

        let (kind, target) = if self.layout.sidebar.contains(x, y) {
            let Some((kind, path)) = self.sidebar.context_target(self.layout.sidebar, (x, y))
            else {
                return;
            };

            let kind = match kind {
                files_sidebar::ContextKind::Place { empty_trash } => {
                    MenuKind::Place { empty_trash }
                }
                files_sidebar::ContextKind::LocalShare => MenuKind::LocalShare,
                files_sidebar::ContextKind::Device => MenuKind::Device,
            };
            (kind, Some(path))
        } else if self.layout.items.contains(x, y) {
            self.clear_sidebar_focus();

            if let Some(index) = row
                && let Some((path, kind)) = self.row_path(index)
            {
                if !self
                    .list
                    .entries
                    .selected(self.list.entries.visible()[index])
                {
                    self.list.choose(index, self.layout, false, false);
                    self.list_changed();
                }

                if !kind.is_directory() {
                    let intent = crate::app::ops_ui::ArchiveIntent::Menu {
                        at: (x, y),
                        serial: self.seat.serial(),
                        shift: self.input.mods.shift(),
                    };
                    self.probe_file_action(path, intent);
                    return;
                }
                (self.folder_menu(&path), Some(path))
            } else {
                (
                    MenuKind::Empty {
                        show_sort: self.settings.grid.active,
                    },
                    None,
                )
            }
        } else if is_current_folder_context_area(
            self.layout,
            self.pathbar.edit.is_some(),
            self.filter.query.is_some(),
            self.pathbar
                .drop_target(x, y)
                .is_some_and(|(_, path)| path != self.current()),
            (x, y),
        ) {
            self.clear_sidebar_focus();
            (
                MenuKind::Empty {
                    show_sort: self.settings.grid.active,
                },
                None,
            )
        } else {
            return;
        };

        self.show_menu(kind, (x, y), target);
    }
}

pub(crate) fn is_current_folder_context_area(
    layout: Layout,
    path_editing: bool,
    filtering: bool,
    on_parent_crumb: bool,
    (x, y): (i32, i32),
) -> bool {
    layout.columns.contains(x, y)
        || (!path_editing && !filtering && !on_parent_crumb && layout.path.contains(x, y))
}
