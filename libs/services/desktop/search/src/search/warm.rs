//! Start the search indexes from their persisted copies and check those copies off the
//! search thread (`launcher-index-cache`).

use std::{sync::Arc, thread};

use super::{
    Shared,
    app_cache::{self, Catalog},
    files::FileNames,
};
use crate::{Applications, DesktopEntry};
use stilra_desktop_entries::application_dirs;

/// The visible application commands: the cached list now, rebuilt on a worker if it went stale.
pub(super) fn applications(shared: &Arc<Shared>) -> Vec<DesktopEntry> {
    let dirs = application_dirs();

    if !shared.persisted {
        return Applications::scan(&dirs)
            .visible_commands()
            .cloned()
            .collect();
    }
    stilra_sys::opt_active!("launcher-index-cache");

    let Some(served) = app_cache::load(&dirs) else {
        let mut catalog = Catalog::build(&dirs);
        catalog.save_later();

        return catalog.entries;
    };
    let shared = shared.clone();
    let copy = served.clone();
    spawn("desktop-search-apps", move || {
        if let Some(fresh) = app_cache::revalidate(&dirs, &copy) {
            shared.refresh(Some(fresh), None);
        }
    });

    served
}

/// The file-name index: the persisted one, complete at once, with a worker re-walking only
/// the directories that changed; else a recording walk the caller saves once it completes.
pub(super) fn files(shared: &Arc<Shared>) -> FileNames {
    if !shared.persisted {
        return FileNames::new();
    }
    stilra_sys::opt_active!("launcher-index-cache");

    let roots = FileNames::roots();
    let Some((stored, names)) = FileNames::stored()
        .and_then(|stored| Some((stored.clone(), FileNames::load(roots.clone(), stored)?)))
    else {
        return FileNames::recording(roots);
    };
    let shared = shared.clone();
    spawn("desktop-search-files", move || {
        if let Some(fresh) = FileNames::revalidate(roots, stored) {
            shared.refresh(None, Some(fresh));
        }
    });

    names
}

fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    let _ = thread::Builder::new().name(name.into()).spawn(work);
}
