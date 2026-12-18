use stilra_dbus::notification::error_notice;

use super::App;

impl App {
    pub(super) fn notify_network_error(&self, message: &str) {
        let Some(link) = &self.network.service else {
            return;
        };
        let result = link.start().and_then(|()| {
            link.command(|_, bus| {
                bus.send(error_notice(
                    "Files",
                    "files",
                    "Network connection failed",
                    message,
                ))
                .map(drop)
            })
        });
        if let Err(error) = result {
            stilra_log::debug!(
                "network",
                request = self.network.token,
                error_kind = error.kind(),
                "desktop notification unavailable; error remains in Files"
            );
        }
    }
}
