use files_app_nav::prelude::*;
use files_app_ops::prelude::*;
use stilra_sys::inotify::{DirectoryWatch, WatchId};

use super::{App, Result};
use crate::app::ops_ui::clipboard::ClipboardImpl;

pub(super) fn watched(
    app: &mut App,
    watch: &DirectoryWatch,
    clipboard: Option<WatchId>,
) -> Result<bool> {
    let mut clipboard_changed = false;
    let mut properties_changed = false;
    watch.drain(|event| {
        properties_changed |= app.properties_affected(&event);

        if clipboard.is_some() && event.watch == clipboard {
            clipboard_changed = true;
        } else {
            clipboard_changed |= event.overflow();
            app.watch_change(event);
        }
    })?;

    if properties_changed {
        app.refresh_properties();
    }

    if clipboard_changed {
        app.refresh_clipboard();
    }

    Ok(true)
}
