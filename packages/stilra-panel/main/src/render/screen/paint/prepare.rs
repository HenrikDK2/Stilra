//! The rail's widgets and pixels, made before its first frame and after a size change.

use super::*;

impl Screen {
    pub(in crate::render::screen) fn resize_rail_pixels(&mut self, len: usize) {
        let shrinking = len < self.pixels.len();
        self.pixels.resize(len, 0);

        // PERF: closing can precede the narrow configure. Reclaim drawer storage
        // only once the rail fits, unless the drawer has already reopened.
        if shrinking
            && self.logical.0 == crate::rail::paint::RAIL_WIDTH as u32
            && self.drawer.is_none()
        {
            self.trim_idle_caches();
        }
    }

    pub(super) fn prepare_rail(
        &mut self,
        content: &mut Content,
        (desktop, output): (&Desktop, stilra_wlclient::OutputId),
        len: usize,
    ) {
        if self.rail.is_none() {
            let rail = content.rail(self.logical.1 as i32, desktop, output);
            self.tiles = crate::dashboard::drawer::Tiles::from_services(
                content.services.view(),
                &crate::status::providers::Status::indicators(&content.services),
            );
            self.dirty =
                vec![false; rail.widgets.len() + 4 + crate::dashboard::drawer::CONTROLS.len()];
            self.dirty[0] = true;
            self.rail = Some(rail);
            self.layout_tray(content);
            self.preload_dock_icons(content, output);
            self.reflow = reflow::repaint(self.logical.0 as i32, self.logical.1 as i32, self.scale);
            self.apply_live();
            self.apply_zerotier();
            self.resize_rail_pixels(len);
        }
    }
}
