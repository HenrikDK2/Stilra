//! What wm keeps for the screen sharing portal: its connections and settings, the picker
//! feed (`picker.rs`), global shortcuts (`shortcuts.rs`) and the share key binds and
//! scope requests (`actions.rs`). The protocol itself is `handlers/capture/share.rs`.

use crate::handlers::desktop::panel::capture::PanelCaptureState as _;
use crate::user_data::Data;
mod actions;
pub(crate) use actions::ShareActions;
pub(crate) mod picker;
mod streams;
pub(crate) use streams::ShareStreams;
pub(crate) mod shortcuts;

use crate::state::State;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use stilra_protocols::server::share::wm_share_v1::{self as manager};
use wayland_server::Resource;
use wm_core::config::Remember;
use wm_core::config::ResizeMode;
use wm_core::config::ShareSettings;
use wm_core::config::StreamSize;

/// Per-bind state: whether the portal owns its D-Bus name.
#[derive(Default)]
pub(crate) struct Bind {
    pub(crate) ready: AtomicBool,
}

/// The screenshare settings the portal needs.
pub(crate) fn send_config(bind: &WmShareV1, settings: &ShareSettings) {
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

pub(crate) trait ShareConfig {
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

        for bind in &self.consent.share.binds {
            send_config(bind, &settings);
        }
    }

    fn ready_bind(&self) -> Option<&WmShareV1> {
        self.consent.share.binds.iter().find(|bind| {
            bind.data::<Data<Bind>>()
                .is_some_and(|data| data.ready.load(Ordering::Relaxed))
        })
    }
}
