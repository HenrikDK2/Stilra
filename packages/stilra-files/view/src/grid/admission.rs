use std::{ffi::OsStr, path::Path};

use files_core::{Entries, EntryId, Kind};
use files_ops::{lanes::Priority, thumb};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Image,
    Video,
}

/// Native identification reads a header, so admit only regular files in view.
pub fn lane(entries: &Entries, id: EntryId, priority: Priority) -> Option<Lane> {
    let name = entries.name(id)?;
    let path = Path::new(name);
    match entries.kind(id)? {
        Kind::File => {}
        Kind::Link if files_ops::launcher::is_launcher(path) => return Some(Lane::Image),
        _ => return None,
    }
    if preview_name(name) {
        Some(Lane::Image)
    } else if thumb::native_candidate(path) {
        matches!(priority, Priority::Visible).then_some(Lane::Image)
    } else {
        thumb::video_mime(name).map(|_| Lane::Video)
    }
}

pub fn companion_program(name: &OsStr) -> Option<&OsStr> {
    let path = Path::new(name);
    if !matches!(
        path.extension()?.to_str()?,
        "png" | "svg" | "ico" | "desktop"
    ) {
        return None;
    }
    let stem = path.file_stem()?;
    thumb::native_candidate(Path::new(stem)).then_some(stem)
}

fn preview_name(name: &OsStr) -> bool {
    let path = Path::new(name);

    if files_ops::launcher::is_launcher(path)
        || stilra_desktop_entries::is_app_image(path)
        || files_ops::thumb::is_pe_name(path)
    {
        return true;
    }

    thumb::supported_path(path)
        || path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use crate::list::List;
    use stilra_app::ui::{IconKind, widgets::ItemPreview};

    #[test]
    fn native_headers_are_visible_regular_file_work_only() {
        let mut entries = Entries::default();
        for name in ["launcher", "launch.sh", "game.BIN"] {
            let id = entries.push(name.as_ref(), Kind::File).unwrap();
            assert_eq!(lane(&entries, id, Priority::Visible), Some(Lane::Image));
            assert_eq!(lane(&entries, id, Priority::Prefetch), None);
        }
        for kind in [Kind::Directory, Kind::Link, Kind::Other] {
            let id = entries.push("launcher".as_ref(), kind).unwrap();
            assert_eq!(lane(&entries, id, Priority::Visible), None);
        }
        let link = entries
            .push("shortcut.desktop".as_ref(), Kind::Link)
            .unwrap();
        assert_eq!(lane(&entries, link, Priority::Prefetch), Some(Lane::Image));
        let pe = entries.push("Setup.ExE".as_ref(), Kind::File).unwrap();
        assert_eq!(lane(&entries, pe, Priority::Prefetch), Some(Lane::Image));
    }

    #[test]
    fn every_image_format_files_can_decode_has_a_preview() {
        for (format, extensions) in files_ops::thumb::FORMATS {
            for extension in *extensions {
                let name = format!("picture.{}", extension.to_uppercase());
                assert!(preview_name(name.as_ref()), "{format}: {name}");
            }
        }
        assert!(preview_name("drawing.svg".as_ref()));
        assert!(!preview_name("notes.txt".as_ref()) && !preview_name("png".as_ref()));
    }

    #[test]
    fn only_exact_companions_invalidate_native_art() {
        for name in [
            "app.bin.png",
            "app.bin.ico",
            "app.bin.svg",
            "app.bin.desktop",
        ] {
            assert_eq!(
                companion_program(name.as_ref()),
                Some(OsStr::new("app.bin"))
            );
        }
        assert_eq!(
            companion_program("app.png".as_ref()),
            Some(OsStr::new("app"))
        );
        for name in ["app.png.bak", "app.txt.png", "app.PNG", ".desktop"] {
            assert_eq!(companion_program(name.as_ref()), None);
        }
    }

    #[test]
    fn a_changed_program_loses_its_glyph_and_pending_work() {
        use super::super::{Job, Thumbnails};
        use std::sync::atomic::Ordering;
        let mut list = List::default();
        let id = list.entries.push("launcher".as_ref(), Kind::File).unwrap();
        let mut thumbs = Thumbnails::default();
        let executable = |thumbs: &Thumbnails| {
            matches!(
                list.preview(id, Some(thumbs)),
                ItemPreview::Icon(IconKind::Executable, false)
            )
        };
        assert!(!executable(&thumbs));
        thumbs.programs.insert(id, 0);
        assert!(thumbs.has_previews() && executable(&thumbs));
        thumbs.pending = vec![Job {
            id,
            generation: 0,
            slot: 0,
        }];
        thumbs.invalidate(id);
        assert_ne!(thumbs.generation.load(Ordering::Relaxed), 0);
        assert!(!thumbs.has_previews() && !executable(&thumbs));
        thumbs.programs.insert(id, 0);
        thumbs.reset();
        assert!(!thumbs.has_previews() && !executable(&thumbs));
    }
}
