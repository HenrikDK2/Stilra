use std::path::PathBuf;

use super::ArchiveIntent;

pub struct PendingProbe {
    pub token: u64,
    pub generation: u64,
    pub path: PathBuf,
    pub intent: ArchiveIntent,
}

impl super::ArchiveUi {
    pub fn cancel_menu(&mut self) -> Option<u64> {
        self.probe
            .take_if(|probe| matches!(probe.intent, ArchiveIntent::Menu { .. }))
            .map(|probe| probe.token)
    }

    pub fn take_reply(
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
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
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
