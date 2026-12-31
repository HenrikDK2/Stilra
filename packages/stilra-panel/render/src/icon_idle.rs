//! Idle icon loading and cross-output icon invalidation.

use crate::Screen;
use panel_rail::Content;

/// Advances the queued icon loads by one bounded step on an idle turn; repaints the
/// dock widgets and detail cards showing an icon once it is cached.
pub fn load_icon<'a>(screens: impl IntoIterator<Item = &'a mut Screen>, content: &mut Content) {
    let start = std::time::Instant::now();
    let finished = content.icons.load_next();
    let elapsed = start.elapsed();

    let loaded = finished.as_ref().and_then(Option::as_ref);

    if let Some(app_id) = loaded {
        for screen in screens {
            screen.invalidate_app_icon(app_id);
            screen.invalidate_tray_icon(app_id, content.services.tray.as_ref());
        }
    }

    // Entries, retained bytes, whether a repaint follows, and the step time in ns;
    // printed when an icon finishes. Every step prints its own time.
    if content.measure {
        content.report_icons_idle = true;
        eprintln!("icon-step {}", elapsed.as_nanos());

        if finished.is_some() {
            eprintln!(
                "icon-cache {} {} {} {}",
                content.icons.entries(),
                content.icons.retained_bytes(),
                u8::from(loaded.is_some()),
                elapsed.as_nanos()
            );
        }
    }
}

/// Repaints on every other panel the icons that a new panel loaded for its first frame.
/// Returns whether any panel must paint again.
pub fn share_preloaded_icons<'a>(
    screens: impl IntoIterator<Item = (u32, &'a mut Screen)>,
    content: &mut Content,
) -> bool {
    let preloaded = std::mem::take(&mut content.preloaded_icons);
    let mut repaint = false;

    for (output, screen) in screens {
        for (_, app_id) in preloaded.iter().filter(|(by, _)| *by != output) {
            screen.invalidate_app_icon(app_id);
            screen.invalidate_tray_icon(app_id, content.services.tray.as_ref());
            repaint = true;
        }
    }

    repaint
}

/// Signals the benchmark once the icon queue drains and all its repaints are committed.
pub fn report_icons_idle<'a>(mut screens: impl Iterator<Item = &'a Screen>, content: &mut Content) {
    if content.report_icons_idle
        && !content.icons.has_pending()
        && screens.all(|screen| !screen.dirty.iter().any(|dirty| *dirty))
    {
        eprintln!("panel-icons-idle");
        content.report_icons_idle = false;
    }
}
