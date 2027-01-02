//! What wm keeps for the screen sharing portal: its connections and settings, the picker
//! feed (`picker.rs`), global shortcuts (`shortcuts.rs`) and the share key binds and
//! scope requests (`actions.rs`). The protocol itself is `wm-capture-proto`'s `share.rs`.

use wm_links::panel_capture::PanelCaptureLive as _;
pub mod actions;
pub use actions::ShareActions;
pub mod picker;
pub mod streams;
pub use streams::ShareStreams;

use std::sync::atomic::Ordering;
use stilra_protocols::server::share::wm_share_v1::{
    WmShareV1, {self as manager},
};
use wm_settings::config::{Remember, ResizeMode, ShareSettings, StreamSize};
use wm_state::State;

pub use wm_capture_model::share::Bind;

/// The screenshare settings the portal needs.
pub fn send_config(bind: &WmShareV1, settings: &ShareSettings) {
    bind.config(
        settings.max_fps,
        match settings.stream_size {
            StreamSize::Auto => manager::StreamSize::Auto,
            StreamSize::Native => manager::StreamSize::Native,
            StreamSize::Half => manager::StreamSize::Half,
            StreamSize::Fhd => manager::StreamSize::Fhd,
        },
        match settings.resize {
            ResizeMode::Fit => manager::SizeMode::Fit,
            ResizeMode::Resize => manager::SizeMode::Resize,
        },
        match settings.remember {
            Remember::Ask => manager::Remember::Ask,
            Remember::Never => manager::Remember::Never,
        },
        settings.keepalive_ms,
        settings.hide_notifications.into(),
        settings.border.into(),
    );
}

pub trait ShareConfig {
    /// Applies the config's stream settings; a change reaches every bound portal.
    fn configure_share(&mut self, settings: ShareSettings);

    /// The bind of a portal that sent `ready`, if any.
    fn ready_bind(&self) -> Option<&WmShareV1>;
}

impl ShareConfig for State {
    fn configure_share(&mut self, settings: ShareSettings) {
        if settings == self.consent.share.settings {
            return;
        }

        let held = self.notification_hold();
        self.consent.share.settings = settings;

        if held != self.notification_hold() {
            self.panel_capture_changed();
        }

        for (bind, _) in &self.consent.share.binds {
            send_config(bind, &settings);
        }
    }

    fn ready_bind(&self) -> Option<&WmShareV1> {
        self.consent
            .share
            .binds
            .iter()
            .find(|(_, state)| state.ready.load(Ordering::Relaxed))
            .map(|(bind, _)| bind)
    }
}
