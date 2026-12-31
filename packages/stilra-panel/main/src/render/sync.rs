//! Brings screens up to date with the desktop and paints them, once per loop pass.

use crate::status::providers::{Indicator, Status};
use crate::status::services::Services;
use crate::{Content, Result, State};
use panel_render::{
    popup::{PopupShell, PopupSources},
    screen::ScreenScene,
};
use stilra_wlclient::{LayerSurface, Size};
use wayland_client::QueueHandle;
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::Layer, zwlr_layer_surface_v1::Anchor,
};

impl State {
    pub(crate) fn sync_service_events(&mut self, content: &Content) {
        self.update_status(&content.services);
        self.sound_apps_stale = true;
        self.sync_tray(content);
        for (_, screen) in self.screens.iter_mut() {
            screen.refresh_tip(content);
        }
    }

    /// Updates rails and dashboards after system or media service events.
    pub fn update_status(&mut self, services: &Services) {
        let indicators = services.indicators();
        self.update_rails(indicators, services.muted_source());

        for (_, screen) in self.screens.iter_mut() {
            screen.options.refresh_rows = true;
            screen.update_controls(services, &indicators);
        }
    }

    fn update_rails(&mut self, indicators: [Option<Indicator>; 10], muted_source: Option<u32>) {
        for (_, screen) in self.screens.iter_mut() {
            if let Some(rail) = &mut screen.rail {
                let status = (self.desktop.layout, muted_source);
                let damage =
                    rail.update_status(indicators, status, |index| screen.dirty[index] = true);

                if let Some(damage) = damage {
                    screen.damage_indicators(damage);
                }
            }
        }
    }

    /// Applies changes from the last batch of wm panel protocol events.
    pub fn update_panel_status(&mut self, services: &mut Services) {
        let layout_changed = std::mem::take(&mut self.desktop.updates.layout);
        let color_changed = services.color != self.color;
        if std::mem::take(&mut self.desktop.updates.brightness) {
            services.pending_brightness.report(self.color.brightness);
        }

        if !layout_changed && !color_changed {
            return;
        }

        services.color = self.color;
        let indicators = services.indicators();

        if layout_changed {
            self.update_rails(indicators, services.muted_source());
        }

        if color_changed {
            for (_, screen) in self.screens.iter_mut() {
                screen.update_controls(services, &indicators);
            }
        }
    }

    /// Brings every rail up to date with the desktop: marks, or a new layout when pills or
    /// app tiles came or went.
    pub fn sync_desktop(&mut self, content: &mut Content, worker: &stilra_icons::ProcessIcons) {
        let animate = content.config.dock_motion == crate::config::DockMotion::Animate
            && crate::dashboard::drawer::animated();
        self.desktop.update_launches(&mut content.dock, animate);

        let focus = std::mem::take(&mut self.desktop.updates.focus);
        let changed = self.desktop.changed || focus;
        stilra_app::profiling::milestone("panel-sync", [changed.into(), 0, 0]);
        if !changed {
            return;
        }

        for path in self.desktop.launches.app_images() {
            content.icons.request_app_image(path, worker);
        }

        if content.measure {
            // Flows wait for this line: the rail now reflects the window count.
            eprintln!("desktop windows {}", self.desktop.window_count());
            if stilra_sys::test_var!("WM_PANEL_MEASURE").is_some_and(|v| v == "stress")
                && let Some(number) = self.desktop.active_number()
            {
                eprintln!("active-workspace {number}");
            }
        }

        // A simultaneous structural, launch or workspace change always takes precedence.
        if !self.desktop.changed {
            for (_, screen) in self.screens.iter_mut() {
                if let Some(rail) = &mut screen.rail {
                    rail.update_focus(&self.desktop, &mut screen.dirty);
                }

                screen.refresh_app_menu(&self.desktop);
                screen.refresh_previews(&self.desktop);
            }
            return;
        }

        let mut plan = content.plan(&self.desktop);

        for (output, screen) in self.screens.iter_mut() {
            plan.output = Some(output);
            screen.update_desktop(&plan, &self.desktop, &content.services, content.measure);
            screen.layout_tray(content);
            screen.refresh_app_menu(&self.desktop);
            screen.refresh_previews(&self.desktop);
        }

        let Some(sources) = self.desktop.window_icons.for_groups(&plan.apps) else {
            return;
        };

        content.icons.update_windows(sources, worker, |id| {
            for (_, screen) in self.screens.iter_mut() {
                screen.invalidate_app_icon(id);
                screen.invalidate_tray_icon(id, content.services.tray.as_ref());
            }
        });
    }

    /// Creates, updates and paints every screen's surface and popup.
    pub fn sync_screens(
        &mut self,
        content: &mut Content,
        queue: &QueueHandle<State>,
    ) -> Result<()> {
        let had_overlay = self
            .screens
            .iter()
            .any(|(_, screen)| screen.drawer.is_some() || screen.popup.is_some());
        self.choose_outputs(&content.config.outputs);
        self.sync_zerotier_watch();
        let pointer = self.seat.pointer_focus();
        let mut cursor_changed = false;
        let result = self.screens.update(
            queue,
            |_| {
                LayerSurface::builder(Layer::Top)
                    .namespace("panel")
                    .anchor(Anchor::Left | Anchor::Top | Anchor::Bottom)
                    // Flush with the screen edge: no margin, so the zone is the rail width.
                    .exclusive_zone(crate::rail::paint::RAIL_WIDTH)
                    .size(Size::new(crate::rail::paint::RAIL_WIDTH as u32, 0))
            },
            |output, screen, frame| {
                screen.set_scale(frame.scale());
                screen.set_session_actions(self.session_actions);
                screen.set_resource_usage(panel_dashboard::ResourceUsage {
                    cpu: self.resources.usage.cpu,
                    ram: self.resources.usage.ram,
                });
                let previous = screen.drawer_input.card_hit;
                screen.refresh_details(content);
                screen.check_app_menu();
                screen.sync_live(&self.live);
                screen.sync_zerotier(&self.zerotier);
                let scene = ScreenScene {
                    desktop: &self.desktop,
                    frost: &self.frost,
                    output: output.id(),
                };
                screen.paint(frame, queue, content, scene)?;
                if let Some(key) = pointer.filter(|key| key.output == output.id()) {
                    cursor_changed = if key.popup {
                        screen.app_menu.is_some()
                    } else {
                        previous != screen.drawer_input.card_hit
                    };
                }
                screen.sync_previews(self.panel.as_ref(), output, queue);
                let shell = PopupShell {
                    wm_base: &self.xdg,
                    compositor: &self.compositor,
                    scaling: &self.scaling,
                    motion: content.config.dock_motion,
                };
                screen.update_popup(output, shell, queue, &mut self.live, &mut content.text);
                let sources = PopupSources {
                    desktop: &self.desktop,
                    frost: &self.frost,
                };
                screen.paint_popup(&self.shm, queue, content, sources, &mut self.live)
            },
        );
        // The list can move under a stationary pointer without a seat event.
        if let Some(key) = pointer.filter(|_| cursor_changed) {
            self.update_pointer_cursor(key);
        }
        // Strength of every network matters only while a Wi-Fi list is open.
        let listed = self.screens.iter().any(|(_, screen)| {
            screen.options.control == Some(crate::dashboard::popup::Control::Wifi)
        });
        if content.services.system.network().is_some()
            && let Err(error) = content.services.system.watch_access_points(listed)
        {
            stilra_log::warn!("action", "cannot watch access points: {error}");
        }

        // A closed card follows no applications, whatever woke the panel last.
        self.sync_sound_apps(content);

        // PERF: reclaim drawer/popup SHM slots, shape/text caches, and heap right after close.
        if had_overlay {
            self.trim_idle_memory(content);
        }

        result
    }
}
