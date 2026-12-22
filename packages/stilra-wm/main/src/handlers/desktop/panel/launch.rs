//! Private correlation between application activation and panel launch feedback.

use super::{
    Panel, State,
    wm_panel_v1::{
        EVT_LAUNCH_APP_IMAGE_MAPPED_SINCE, EVT_LAUNCH_APP_IMAGE_STARTED_SINCE,
        EVT_LAUNCH_STARTED_SINCE,
    },
};

use crate::capture::policy::Origin;
use wayland_server::Resource;

const CAPACITY: usize = 64;

struct Launch {
    id: u32,
    token: String,
    surface: Option<u32>,
    app_image: bool,
}

/// Bounded by issuance. The panel owns the visible feedback lifetime.
#[derive(Default)]
pub(super) struct Launches {
    items: Vec<Launch>,
    next_id: u32,
}

impl State {
    pub(crate) fn launch_started(&mut self, app_id: &str, token: &str, app_image: Option<&[u8]>) {
        let panel = &mut self.panel;

        if app_id.is_empty()
            || app_id.len() > 255
            || !panel
                .clients
                .iter()
                .any(|obj| obj.version() >= EVT_LAUNCH_STARTED_SINCE)
        {
            return;
        }

        let launches = &mut panel.launches;
        launches.next_id = launches.next_id.wrapping_add(1);
        let id = launches.next_id;

        if launches.items.len() == CAPACITY {
            launches.items.remove(0);
        }

        launches.items.push(Launch {
            id,
            token: token.to_owned(),
            surface: None,
            app_image: app_image.is_some(),
        });

        for obj in panel
            .clients
            .iter()
            .filter(|obj| obj.version() >= EVT_LAUNCH_STARTED_SINCE)
        {
            if let Some(path) = app_image
                && obj.version() >= EVT_LAUNCH_APP_IMAGE_STARTED_SINCE
                && obj.client().is_some_and(|client| {
                    client
                        .get_data::<Origin>()
                        .is_some_and(|origin| origin.is_panel(self.session.programs.panel_pid()))
                })
            {
                obj.launch_app_image_started(id, app_id.to_owned(), path.to_vec());
            } else {
                obj.launch_started(id, app_id.to_owned());
            }
        }
    }
}

impl Panel {
    pub(crate) fn launch_token_used(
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

    pub(crate) fn launch_surface_mapped(&mut self, surface: u32, app_id: Option<&str>) {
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
