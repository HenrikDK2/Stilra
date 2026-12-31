//! What wm keeps for the screen sharing portal: its connections and settings, the picker
//! feed (`picker.rs`), global shortcuts (`shortcuts.rs`) and the share key binds and
//! scope requests (`actions.rs`). The protocol itself is `handlers/capture/share.rs`.

use crate::handlers::user_data::Data;
mod actions;
pub(crate) mod picker;
pub(crate) mod shortcuts;

use crate::state::State;
use std::sync::atomic::{AtomicBool, Ordering};
use stilra_protocols::server::share::wm_share_v1::{self as manager, WmShareV1};
use wayland_server::Resource;
use wm_core::config::{Remember, ResizeMode, ShareSettings, StreamSize};

/// Portal-facing share state.
#[derive(Default)]
pub(crate) struct Share {
    pub(crate) binds: Vec<WmShareV1>,
    pub(crate) picker: picker::Pickers,
    /// Scope requests of start commands spawned before the portal sent `ready`.
    pub(crate) pending_scopes: Vec<(u32, String)>,
    /// Output refresh in mHz, for picker output events.
    pub(crate) refresh_mhz: u32,
    /// `screenshare` stream settings; sent to the portal at bind and on change.
    pub(crate) settings: ShareSettings,
    /// GlobalShortcuts triggers of the portal (`shortcuts.rs`).
    pub(crate) shortcuts: shortcuts::Shortcuts,
}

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

impl State {
    /// Applies the config's stream settings; a change reaches every bound portal.
    pub(crate) fn configure_share(&mut self, settings: ShareSettings) {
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

    /// The bind of a portal that sent `ready`, if any.
    pub(crate) fn ready_bind(&self) -> Option<&WmShareV1> {
        self.consent.share.binds.iter().find(|bind| {
            bind.data::<Data<Bind>>()
                .is_some_and(|data| data.ready.load(Ordering::Relaxed))
        })
    }
}
