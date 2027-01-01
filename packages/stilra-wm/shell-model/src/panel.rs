//! What the panel was told and what it asked for. The compositor fills and sends it.

use crate::workspace;
use std::{collections::BTreeMap, fs::File, os::fd::AsFd, sync::Arc, time::Instant};
use stilra_protocols::server::{monitors::wm_monitors_v1::WmMonitorsV1, panel::*};
use wayland_server::Resource;
use wm_panel_v1::{EVT_LAUNCH_APP_IMAGE_MAPPED_SINCE, EVT_LAUNCH_STARTED_SINCE, Mode, WmPanelV1};
use wm_surface_model::icon::ToplevelIcon;

#[derive(Default)]
pub struct Panel {
    pub dirty: bool,
    pub groups: Vec<workspace::Subscription>,
    pub clients: Vec<WmPanelV1>,
    /// The notifications daemon's objects: they receive `notification_hold` only.
    pub holders: Holders,
    pub icons: BTreeMap<u32, WindowIcon>,
    pub icons_dirty: bool,
    pub sketches: [Sketch; 10],
    pub live: Live,
    pub primary: Primary,
    pub launches: Launches,
}

impl Panel {
    pub fn forget_holder(&mut self, obj: &wm_panel_v1::WmPanelV1) {
        self.holders.objects.retain(|holder| holder != obj);
    }
    pub fn launch_token_used(
        &mut self,
        token: &str,
        surface: u32,
        mapped: bool,
        app_id: Option<&str>,
    ) {
        let Some(index) = self
            .launches
            .items
            .iter()
            .position(|launch| launch.token == token)
        else {
            return;
        };

        if mapped {
            self.finish_launch(index, app_id);
        } else {
            self.launches.items[index].surface = Some(surface);
        }
    }

    pub fn launch_surface_mapped(&mut self, surface: u32, app_id: Option<&str>) {
        if self.launches.items.is_empty() {
            return;
        }

        while let Some(index) = self
            .launches
            .items
            .iter()
            .position(|launch| launch.surface == Some(surface))
        {
            self.finish_launch(index, app_id);
        }
    }

    fn finish_launch(&mut self, index: usize, app_id: Option<&str>) {
        let launch = self.launches.items.remove(index);

        for obj in self
            .clients
            .iter()
            .filter(|obj| obj.version() >= EVT_LAUNCH_STARTED_SINCE)
        {
            if launch.app_image
                && obj.version() >= EVT_LAUNCH_APP_IMAGE_MAPPED_SINCE
                && let Some(app_id) = app_id.filter(|id| !id.is_empty())
            {
                obj.launch_app_image_mapped(launch.id, app_id.to_owned());
            }

            obj.launch_mapped(launch.id);
        }
    }
}

#[derive(Default)]
pub struct Holders {
    pub objects: Vec<WmPanelV1>,
    /// Last value sent to every object.
    pub sent: bool,
    /// Id of the focused output sent last.
    pub focused: u32,
}

pub struct WindowIcon {
    pub generation: u64,
    pub app_id: String,
    pub pid: u32,
    pub icon: Option<Arc<ToplevelIcon>>,
    pub pixels: Option<(u32, File)>,
}

impl WindowIcon {
    pub fn send(&self, client: &WmPanelV1, window: u32) {
        let name = self.icon.as_ref().and_then(|icon| icon.name.clone());
        client.window_icon(
            window,
            self.app_id.clone(),
            self.pid,
            name.unwrap_or_default(),
        );

        if let Some((side, pixels)) = &self.pixels {
            client.window_icon_pixels(window, *side, pixels.as_fd());
        }
    }
}

#[derive(Default)]
pub struct Sketch {
    pub floating: bool,
    pub windows: Vec<Window>,
}

#[derive(Default)]
pub struct Window {
    pub rect: [u32; 4],
    pub app_id: String,
    pub focused: bool,
    pub urgent: bool,
}

impl Sketch {
    pub fn send(&self, obj: &WmPanelV1, index: usize) {
        obj.workspace(
            index as u32 + 1,
            if self.floating {
                Mode::Floating
            } else {
                Mode::Tiling
            },
        );

        for w in &self.windows {
            let [x, y, width, height] = w.rect;
            // The generated event writer converts this String to a NUL-terminated CString.
            let mut app_id = String::with_capacity(w.app_id.len() + 1);
            app_id.push_str(&w.app_id);
            obj.window(x, y, width, height, app_id, w.focused.into());

            if w.urgent && obj.version() >= 3 {
                obj.urgent();
            }
        }
    }
}

pub struct Viewer {
    pub session: u32,
    pub id: u32,
    pub name: String,
}

pub struct Named {
    pub session: u32,
    pub app: String,
    pub source: String,
}

pub struct Grant {
    pub id: String,
    pub app_key: String,
    pub source_label: String,
    pub persist_mode: u32,
}

#[derive(Default)]
pub struct Live {
    pub started: Vec<(u32, Instant)>,
    pub named: Vec<Named>,
    pub viewers: Vec<Viewer>,
    pub grants: Vec<Grant>,
    pub changed: bool,
}

#[derive(Default)]
pub struct Primary {
    /// Name sent last.
    pub sent: String,
    pub screens: Vec<WmMonitorsV1>,
}

pub struct Launch {
    pub id: u32,
    pub token: String,
    pub surface: Option<u32>,
    pub app_image: bool,
}

/// Bounded by issuance. The panel owns the visible feedback lifetime.
#[derive(Default)]
pub struct Launches {
    pub items: Vec<Launch>,
    pub next_id: u32,
}
