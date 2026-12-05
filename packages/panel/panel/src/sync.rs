//! Brings screens up to date with the desktop and paints them, once per loop pass.

use crate::providers::{Indicator, Status};
use crate::services::Services;
use crate::{Content, Result, State};
use wayland_client::{
    QueueHandle,
    protocol::{wl_compositor::WlCompositor, wl_shm::WlShm},
};

use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1;

impl State {
    /// Updates rails and dashboards after system or media service events.
    pub fn update_status(&mut self, services: &Services) {
        let indicators = services.indicators();
        self.update_rails(indicators);

        for screen in self.screens.values_mut() {
            screen.refresh_details(services, true);
            screen.update_controls(services, &indicators);
        }
    }

    fn update_rails(&mut self, indicators: [Option<Indicator>; 10]) {
        for screen in self.screens.values_mut() {
            if let Some(rail) = &mut screen.rail {
                rail.update_status(indicators, self.desktop.layout, |index| {
                    screen.dirty[index] = true
                });
            }
        }
    }

    /// Applies changes from the last batch of wm panel protocol events.
    pub fn update_panel_status(&mut self, services: &mut Services) {
        let layout_changed = std::mem::take(&mut self.desktop.layout_changed);
        let color_changed = services.color != self.color;

        if !layout_changed && !color_changed {
            return;
        }

        services.color = self.color;
        let indicators = services.indicators();

        if layout_changed {
            self.update_rails(indicators);
        }

        if color_changed {
            for screen in self.screens.values_mut() {
                screen.update_controls(services, &indicators);
            }
        }
    }

    /// Brings every rail up to date with the desktop: marks, or a new layout when pills or
    /// app tiles came or went.
    pub fn sync_desktop(&mut self, content: &mut Content) {
        if !self.desktop.changed {
            return;
        }

        if content.measure {
            // Flows wait for this line: the rail now reflects the window count.
            eprintln!("desktop windows {}", self.desktop.window_count());
        }

        let plan = content.plan(&self.desktop);

        for screen in self.screens.values_mut() {
            let Some(rail) = &mut screen.rail else {
                continue;
            };

            if rail.plan.numbers.len() == plan.numbers.len() && rail.plan.apps == plan.apps {
                rail.update_desktop(&plan.numbers, &self.desktop, &mut screen.dirty);
            } else {
                screen.reset();
            }
        }
    }

    /// Creates, updates and paints every screen's surface and popup.
    pub fn sync_screens(
        &mut self,
        content: &mut Content,
        (compositor, shell, shm, handle): (
            &WlCompositor,
            &ZwlrLayerShellV1,
            &WlShm,
            &QueueHandle<State>,
        ),
    ) -> Result<()> {
        for (&id, screen) in &mut self.screens {
            screen.refresh_details(&content.services, false);
            screen.check_app_menu();

            if screen.surface.is_none() {
                screen.create(id, compositor, shell, &self.scaling, handle)
            }

            screen.sync_live(&self.live);

            screen.sync_blur(&self.blur, compositor, handle);
            screen.paint(id, shm, handle, content, &self.desktop)?;
            screen.update_popup(id, &self.xdg, compositor, handle, &mut self.live);

            screen.paint_popup(shm, handle, content, &self.desktop, &mut self.live)?;
        }

        Ok(())
    }
}
