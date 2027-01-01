//! The companion programs a config starts: launcher, wallpaper, notifications and panel.

use crate::session::notice::SessionNoticeState as _;
use crate::state::State;
use std::io;
use std::path::Path;

pub(super) fn default_launcher() -> String {
    const SEEK: &str = "stilra-seek";

    if std::env::var("STILRA_SEEK").as_deref() != Ok("off")
        && stilra_desktop::executable(SEEK).is_some()
    {
        SEEK.into()
    } else {
        String::new()
    }
}

/// Flows set `WM_TEST_COMPANIONS=off` so default-started companions stay away.
pub(super) fn companions_off() -> bool {
    stilra_sys::test_var!("WM_TEST_COMPANIONS").is_some_and(|v| v == "off")
}

/// Behaviour of [`State`] for this module.
pub trait ConfigCompanionsState: Sized {
    /// Starts the wallpaper with the block's arguments, or its defaults without a block,
    /// unless the config turns it off. `WM_TEST_COMPANIONS=off` changes only the default.
    fn configure_wallpaper(&mut self, args: Option<Vec<String>>, off: bool, path: Option<&Path>);

    fn configure_notifications(&mut self, setting: Option<bool>, path: Option<&Path>);

    /// `WM_TEST_COMPANIONS=off` changes the default. An explicit setting still applies.
    fn configure_panel(&mut self, setting: Option<bool>, path: Option<&Path>);

    fn companion_error(&mut self, name: &str, error: io::Error);
}

impl ConfigCompanionsState for State {
    /// Starts the wallpaper with the block's arguments, or its defaults without a block,
    /// unless the config turns it off. `WM_TEST_COMPANIONS=off` changes only the default.
    fn configure_wallpaper(&mut self, args: Option<Vec<String>>, off: bool, path: Option<&Path>) {
        let tests_off = args.is_none() && companions_off();
        let args = (!off && !tests_off).then(|| args.unwrap_or_default());

        if let Err(e) = self.session.programs.wallpaper(args, path) {
            self.companion_error("Wallpaper", e);
        }
    }

    fn configure_notifications(&mut self, setting: Option<bool>, path: Option<&Path>) {
        let enabled = setting.unwrap_or(!companions_off())
            && std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
        if let Err(error) = self.session.programs.notifications(enabled.then_some(path)) {
            stilra_log::warn!("app", "notification daemon failed: {error}");
        }
    }

    /// `WM_TEST_COMPANIONS=off` changes the default. An explicit setting still applies.
    fn configure_panel(&mut self, setting: Option<bool>, path: Option<&Path>) {
        let enabled = setting.unwrap_or(!companions_off());

        if let Err(e) = self.session.programs.panel(enabled.then_some(path)) {
            self.companion_error("Panel", e);
        }

        if let Err(e) = self.session.programs.lock_watch(!companions_off()) {
            stilra_log::warn!("config", "lock watcher failed: {e}");
        }
    }

    fn companion_error(&mut self, name: &str, error: io::Error) {
        self.show_notice(&format!(
            "{name} failed: {error}. Check {} settings in {}.",
            name.to_ascii_lowercase(),
            self.overlays.notice.path
        ));
    }
}
