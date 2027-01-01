//! Changing the output size or the output set while running (headless outputs
//! added at startup, a KMS output that comes back on another monitor).

use super::outputs;
use crate::state::{PixelStorage, State};
use crate::{prelude::*, render::Damage};
use wm_core::focus::ConnectedMonitor;

/// Output size behaviour of the compositor.
pub(crate) trait OutputSizeState {
    fn frame_bytes(&self) -> usize;
    /// Places outputs in the logical space and the canvas, and reallocates
    /// the canvas when its size changed.
    /// Returns whether the canvas has another size now.
    fn repack_outputs(&mut self) -> bool;
    fn resize_canvas(&mut self, w: i32, h: i32);
    /// The KMS output came back, possibly on another monitor.
    fn display_replaced(&mut self, id: u32, size: (i32, i32), refresh_mhz: i32);
    /// Resends output state, damages the canvas, gives every output its
    /// monitor and relayouts.
    fn outputs_changed(&mut self);
    fn damage_output_layout(&mut self, area: wm_core::layout::Rect);
    fn refresh_output_layout(&mut self);
    /// Hands the connected outputs to the window model, which decides what each one shows.
    /// Outputs it has no workspace for stay off.
    fn sync_output_monitors(&mut self);
    /// Returns the ids of the outputs without a workspace.
    fn connect_monitors(&mut self) -> Vec<u32>;
}

impl OutputSizeState for State {
    #[inline]
    fn frame_bytes(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }

    fn repack_outputs(&mut self) -> bool {
        outputs::place_in_row(&mut self.outputs);
        let (w, h) = outputs::pack(&mut self.outputs);
        let resized = (w, h) != (self.w, self.h);

        if resized {
            self.resize_canvas(w, h);
        }

        self.place_views();

        self.scale = self.outputs[0].scale;
        self.follow_cursor_scale();

        resized
    }

    fn resize_canvas(&mut self, w: i32, h: i32) {
        // Reads the old canvas size, so it runs before that changes.
        self.capture_canvas_changed();

        self.w = w;
        self.h = h;
        // Capture readback reallocates the frame at the new size on demand.
        self.frame = PixelStorage::default();

        if let Some(output) = &mut self.render.output_color {
            output.resize_memory(w, h);
        }

        self.direct.presented = None;
        self.dirty = Damage::new(w, h);

        for surface in &mut self.surfaces {
            surface.damage = Damage::new(w, h);
        }

        // Notice banners are placed for the old size.
        self.overlays.banner = None;
        self.overlays.notice.previous = None;

        let x = self.pointer.hover.position.0.clamp(0.0, f64::from(w - 1));
        let y = self.pointer.hover.position.1.clamp(0.0, f64::from(h - 1));
        self.pointer.hover.position = (x, y);
    }

    fn display_replaced(&mut self, id: u32, size: (i32, i32), refresh_mhz: i32) {
        // Of several outputs the display comes back with one; the others follow.
        let known = self.outputs.iter().position(|output| output.id == id);
        let output = &mut self.outputs[known.unwrap_or(0)];

        if output.native_size() == size && output.refresh_mhz == refresh_mhz {
            return;
        }

        output.refresh_mhz = refresh_mhz;
        output.set_native_size(size);
        self.consent.share.refresh_mhz = self.outputs[0].refresh_mhz as u32;
        if self.repack_outputs() {
            self.stop_direct_captures();
        }
        self.lock_outputs_changed();
        self.trace_outputs();
        self.outputs_changed();
    }

    #[inline]
    fn outputs_changed(&mut self) {
        self.damage_output_layout(self.bounds());
        self.refresh_output_layout();
    }

    #[inline]
    fn damage_output_layout(&mut self, area: wm_core::layout::Rect) {
        self.dirty.add(area);
    }

    #[inline]
    fn refresh_output_layout(&mut self) {
        self.announce_scale();
        self.sync_output_monitors();
        self.arrange();
    }

    fn sync_output_monitors(&mut self) {
        let left_out = self.connect_monitors();
        self.displays.dark.clear();

        if !left_out.is_empty() {
            while let Some(index) = self
                .outputs
                .iter()
                .position(|output| left_out.contains(&output.id))
            {
                let name = self.take_output(index);
                self.displays.dark.push(name);
            }

            self.repack_outputs();
            self.connect_monitors();

            // The banner is placed for the size the canvas has now.
            if let Some(message) = self.displays.dark_outputs() {
                self.show_notice(&message);
            }
        }

        self.sync_output_gap_scales();
        self.announce_primary_output();
    }

    fn connect_monitors(&mut self) -> Vec<u32> {
        let connected: Vec<_> = self
            .outputs
            .iter()
            .map(|output| ConnectedMonitor {
                id: output.id,
                area: output.canvas,
                logical: output.logical_rect(),
                workspaces: self
                    .displays
                    .monitors
                    .of(output)
                    .map(|settings| settings.workspaces)
                    .unwrap_or_default(),
            })
            .collect();
        let rules = self.displays.monitors.rules(&self.outputs);

        self.model.connect_monitors(&connected, &rules)
    }
}

/// Another monitor can be connected while another console shows.
#[cfg(feature = "unit-tests")]
#[stilra_unit::test]
fn a_replaced_display_keeps_its_windows_and_pointer_on_screen() {
    let (harness, _client) = crate::testing::PassHarness::new(false);
    let (_display, mut state) = harness.into_parts();
    state.display_replaced(1, (1920, 1080), 60_000);
    state.model.insert_with_geometry(7, None, None);
    state.model.insert_with_geometry(8, None, None);
    let corner = wm_core::layout::Rect::new(1500, 800, 400, 250);
    assert!(state.model.set_float(8, true, corner));
    state.arrange();
    state.pointer.hover.position = (1900.0, 1070.0);
    let before = state.model.rect(7).unwrap();
    assert!(before.w > 1280, "the window fills the first display");

    state.dirty.clear();
    state.display_replaced(1, (1280, 720), 144_000);
    let bounds = wm_core::layout::Rect::new(0, 0, 1280, 720);
    assert_eq!(state.bounds(), bounds);
    assert_eq!(state.outputs[0].native_size(), (1280, 720));
    assert_eq!(state.outputs[0].refresh_mhz, 144_000);
    for window in [7, 8] {
        let after = state.model.rect(window).unwrap();
        assert_eq!(after.clip(bounds), after, "window {window}");
    }
    assert_eq!(state.pointer.hover.position, (1279.0, 719.0));
    assert_eq!(state.dirty.iter().next(), Some(bounds));

    // The same display changes nothing.
    state.dirty.clear();
    state.display_replaced(1, (1280, 720), 144_000);
    assert!(state.dirty.is_empty());
}
