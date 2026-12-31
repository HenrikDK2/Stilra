use super::{App, ArchiveIntent, ExtractAction, PathBuf, PendingProbe, Priority, Task};
use crate::app::menu::MenuKind;
use files_ops::loader::FileAction;

impl App {
    pub(in crate::app) fn cancel_menu_probe(&mut self) {
        if let Some(token) = self.ops.archive.cancel_menu() {
            self.lanes.cancel(token);
        }
    }

    pub(in crate::app) fn probe_file_action(&mut self, path: PathBuf, intent: ArchiveIntent) {
        let generation = self.row_generation();
        let token = crate::app::next_token();
        if self.lanes.load(
            token,
            self.mounts.device(&path),
            Priority::Visible,
            Task::FileAction {
                path: path.clone(),
                archive_only: matches!(intent, ArchiveIntent::Folder),
            },
        ) {
            self.ops.archive.probe = Some(PendingProbe {
                token,
                generation,
                path,
                intent,
            });
        } else {
            self.report("Could not queue file check".into());
        }
    }

    pub(in crate::app) fn file_action_reply(
        &mut self,
        token: u64,
        path: PathBuf,
        action: FileAction,
    ) {
        let generation = self.row_generation();
        let Some(intent) = self.ops.archive.take_reply(
            token,
            generation,
            &path,
            matches!(action, FileAction::ArchiveOnly(_)),
            &self.list.entries,
        ) else {
            return;
        };
        match (intent, action) {
            (ArchiveIntent::Open, action) => self.open_with_default(path, action),
            (ArchiveIntent::Folder, FileAction::ArchiveOnly(Some(stamp))) => {
                self.begin_extract(path, ExtractAction::ChooseFolder(stamp));
            }
            (ArchiveIntent::Menu { at, serial, shift }, action) => {
                let enabled = self.archiver_available();

                let kind = if let FileAction::Extract(stamp) = action {
                    self.trace
                        .emit(format_args!("files-archive-menu enabled={enabled}"));

                    if !enabled {
                        self.trace.emit(format_args!(
                            "files-archiver-missing Install libarchive (bsdtar)"
                        ));
                    }

                    MenuKind::archive(serial, enabled.then_some(stamp), shift)
                } else if let FileAction::Run { terminal } = action {
                    MenuKind::context(serial, true, terminal, shift)
                } else {
                    MenuKind::context(serial, false, None, shift)
                };
                self.show_menu(kind, at, Some(path));
            }
            _ => {}
        }
    }
}
