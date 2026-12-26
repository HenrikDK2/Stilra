use super::{App, ArchiveIntent, ExtractAction, PathBuf, Priority, Task};
use crate::app::menu::MenuKind;
use files_ops::loader::FileAction;

pub(super) struct PendingProbe {
    token: u64,
    generation: u64,
    path: PathBuf,
    intent: ArchiveIntent,
}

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

impl super::ArchiveUi {
    fn cancel_menu(&mut self) -> Option<u64> {
        self.probe
            .take_if(|probe| matches!(probe.intent, ArchiveIntent::Menu { .. }))
            .map(|probe| probe.token)
    }

    fn take_reply(
        &mut self,
        token: u64,
        generation: u64,
        path: &std::path::Path,
        archive_only: bool,
        entries: &files_core::Entries,
    ) -> Option<ArchiveIntent> {
        let intent = self
            .probe
            .take_if(|probe| {
                probe.token == token
                    && probe.generation == generation
                    && probe.path == path
                    && matches!(probe.intent, ArchiveIntent::Folder) == archive_only
            })?
            .intent;
        if matches!(intent, ArchiveIntent::Menu { .. }) {
            let name = path.file_name()?;
            let selected = entries.selection().any(|id| {
                entries.visible().contains(&id)
                    && entries.search_path(id).map_or_else(
                        || entries.find(name) == Some(id),
                        |candidate| candidate == path,
                    )
            });
            if !selected {
                return None;
            }
        }
        Some(intent)
    }
}

#[test]
fn dismissed_or_reselected_archive_probe_cannot_reopen_menu() {
    use files_core::{Entries, Kind};
    let mut entries = Entries::default();
    let id = entries.push("a.zip".as_ref(), Kind::File).unwrap();
    let other = entries.push("b.zip".as_ref(), Kind::File).unwrap();
    entries.view(Default::default(), false, "");
    entries.select(id, false);
    let path = std::path::Path::new("/tmp/a.zip");
    let probe = || {
        Some(PendingProbe {
            token: 7,
            generation: 3,
            path: path.to_owned(),
            intent: ArchiveIntent::Menu {
                at: (0, 0),
                serial: 2,
                shift: false,
            },
        })
    };

    let mut ui = super::ArchiveUi {
        probe: probe(),
        ..Default::default()
    };
    assert_eq!(ui.cancel_menu(), Some(7));
    assert!(ui.take_reply(7, 3, path, false, &entries).is_none());
    ui.probe = probe();
    assert!(ui.take_reply(7, 4, path, false, &entries).is_none());
    entries.select(other, false);
    assert!(ui.take_reply(7, 3, path, false, &entries).is_none());
    entries.select(id, false);
    ui.probe = probe();
    assert!(ui.take_reply(7, 3, path, false, &entries).is_some());
}
