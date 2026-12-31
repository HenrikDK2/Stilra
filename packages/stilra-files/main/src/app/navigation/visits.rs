use super::{Direction, Entries, Navigation, Path, Visit};

pub(super) fn accept_visit(
    queued: bool,
    path: &Path,
    dismiss: impl FnOnce(),
) -> Result<(), String> {
    if !queued {
        return Err(format!("Could not queue listing for {}", path.display()));
    }

    dismiss();
    Ok(())
}

impl Navigation {
    pub(in crate::app) fn installed(&self, path: &Path) -> bool {
        self.pending.is_none()
            && self.installed_generation == Some(self.generation)
            && self.history.path() == path
    }

    /// Only a current successful reply supplies rows for installation and type resolution.
    pub(super) fn complete_listing(
        &mut self,
        generation: u64,
        result: std::io::Result<Entries>,
    ) -> Result<Option<(Visit, Entries)>, String> {
        if generation != self.generation {
            return Ok(None);
        }
        let Some(visit) = self.pending.take() else {
            return Ok(None);
        };

        let entries = result.map_err(|error| {
            self.failed(&visit);
            format!("Could not open {}: {error}", visit.path.display())
        })?;
        if visit.sized {
            self.size_cache.remember(&visit.path, &entries);
        }

        // Revisits may carry stale subtree estimates. A reload of the displayed
        // folder retains its established order while background measurements run.
        self.folder_sizes.settling_estimates = visit.sized
            && !matches!(visit.direction, Direction::Reload)
            && entries
                .all()
                .any(|id| entries.needs_directory_size(id) && entries.size(id).is_some());
        self.size_settled = visit.sized && !self.folder_sizes.settling_estimates;
        Ok(Some((visit, entries)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn visit() -> Visit {
        Visit {
            path: "/dest".into(),
            direction: Direction::Visit,
            start: 0,
            sized: true,
            rescan_before_visit: false,
        }
    }

    #[test]
    fn revisited_estimates_are_provisional_but_reload_keeps_settled_order() {
        for (direction, settled) in [(Direction::Visit, false), (Direction::Reload, true)] {
            let mut nav = Navigation::new("/dest".into());
            let mut rows = Entries::default();
            let id = rows
                .push("folder".as_ref(), files_core::Kind::Directory)
                .unwrap();
            rows.estimate_directory_size(id, 12);
            nav.begin(
                2,
                Visit {
                    direction,
                    ..visit()
                },
            );
            let (_, rows) = nav.complete_listing(2, Ok(rows)).unwrap().unwrap();
            assert!(rows.needs_directory_size(id));
            assert_eq!(nav.size_settled, settled);
        }
    }

    #[test]
    fn rejected_listing_keeps_inline_draft() {
        let mut draft = Some("new file");
        assert!(
            accept_visit(false, Path::new("/dest"), || draft = None)
                .unwrap_err()
                .contains("/dest")
        );
        assert_eq!(draft, Some("new file"));
        accept_visit(true, Path::new("/dest"), || draft = None).unwrap();
        assert_eq!(draft, None);
    }

    #[test]
    fn reveal_requires_installed_generation_and_directory() {
        let mut nav = Navigation::new("/dest".into());
        let target = Path::new("/dest");
        assert!(!nav.installed(target));
        nav.begin(2, visit());
        let (shown, _) = nav
            .complete_listing(2, Ok(Entries::default()))
            .unwrap()
            .unwrap();
        nav.show(shown);
        assert!(nav.installed(target));
        assert!(!nav.installed(Path::new("/other")));
        nav.begin(3, visit());
        assert!(!nav.installed(target));
    }

    #[test]
    fn only_current_success_supplies_icon_rows() {
        let mut nav = Navigation::new("/dest".into());
        let listing = || {
            let mut rows = Entries::default();
            rows.push("note.txt".as_ref(), files_core::Kind::File)
                .unwrap();
            rows
        };
        let mut queued = Vec::new();
        let mut consume = |result: Result<Option<(Visit, Entries)>, String>| {
            if let Some((_, entries)) = result? {
                queued.extend(entries.all().map(|id| entries.name(id).unwrap().to_owned()));
            }
            Ok::<(), String>(())
        };
        nav.begin(2, visit());
        consume(nav.complete_listing(1, Ok(listing()))).unwrap();
        assert!(nav.pending.is_some());
        assert!(
            consume(nav.complete_listing(2, Err(std::io::ErrorKind::PermissionDenied.into())))
                .is_err()
        );
        nav.begin(3, visit());
        consume(nav.complete_listing(3, Ok(listing()))).unwrap();
        consume(nav.complete_listing(3, Ok(listing()))).unwrap();
        assert_eq!(queued, ["note.txt"]);
    }

    #[test]
    fn visible_rows_prioritized_and_inline_stated_entries_skipped() {
        use files_core::{Kind, Sort};
        use files_ops::lanes::Priority;
        use std::ffi::OsString;

        let mut rows = Entries::default();
        // Entries 0..2 already received inline metadata; entries 2..4 did not.
        let a = rows.push("z-stated".as_ref(), Kind::File).unwrap();
        rows.set_metadata(a, 10, Some(100));
        let b = rows.push("y-stated".as_ref(), Kind::File).unwrap();
        rows.set_metadata(b, 20, Some(100));
        let c = rows.push("a-visible-missing".as_ref(), Kind::File).unwrap();
        let d = rows
            .push("m-offscreen-missing".as_ref(), Kind::File)
            .unwrap();
        rows.view(Sort::default(), false, "");

        let mut nav = Navigation::new("/huge".into());
        nav.metadata = Some(0);

        // First submission prioritizes the visible missing row at Priority::Visible.
        let mut first = Vec::new();
        let mut first_visible = false;
        assert_eq!(
            nav.submit_metadata_visible(&rows, &[c, a], |names, dirty, priority| {
                assert!(!dirty);
                first_visible = matches!(priority, Priority::Visible);
                first = names;
                true
            }),
            Some(false)
        );
        assert!(first_visible);
        assert_eq!(first, vec![OsString::from("a-visible-missing")]);
        assert_eq!(nav.metadata, Some(0));

        // Simulate reply filling in `c`.
        assert!(nav.finish_metadata(nav.generation));
        rows.set_metadata(c, 30, Some(100));

        // Next submission skips already-stated `a`, `b`, `c` and requests only `d` at Priority::Metadata.
        let mut second = Vec::new();
        let mut second_meta = false;
        assert_eq!(
            nav.submit_metadata_visible(&rows, &[c, a], |names, dirty, priority| {
                assert!(!dirty);
                second_meta = matches!(priority, Priority::Metadata);
                second = names;
                true
            }),
            Some(false)
        );
        assert!(second_meta);
        assert_eq!(second, vec![OsString::from("m-offscreen-missing")]);
        assert_eq!(nav.metadata, None);
        let _ = (b, d);
    }
}
