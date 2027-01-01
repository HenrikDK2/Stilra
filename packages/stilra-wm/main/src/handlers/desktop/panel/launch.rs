//! Private correlation between application activation and panel launch feedback.

use super::{
    State,
    wm_panel_v1::{EVT_LAUNCH_APP_IMAGE_STARTED_SINCE, EVT_LAUNCH_STARTED_SINCE},
};

use crate::capture::policy::Origin;
use wayland_server::Resource;
use wm_shell_model::panel::Launch;

const CAPACITY: usize = 64;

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
