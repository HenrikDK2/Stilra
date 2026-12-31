use files_dialogs::{Layer, Layout, Operations, Overlay, Target};
use stilra_app::{
    ui::{Rect, Text, Theme, Widgets},
    wl::Error,
};

use crate::app::window::Window;

impl Window {
    pub(in crate::app) fn paint_confirmations(
        &mut self,
        operations: &Operations,
        layout: Layout,
        (text, theme): (&mut Text, &Theme),
        (tint, overlay): (&impl Fn(Target) -> f32, Overlay<'_>),
    ) -> Result<(bool, Layer), Error> {
        self.dialog_card = operations.dialog_card(layout, text);
        self.overlay_layer = Layer::All;

        let Some(surface) = &mut self.dialog_surface else {
            return Ok((false, Layer::All));
        };

        if let (None, Some(draw)) = (self.dialog_card, overlay) {
            // Window-sized and input-transparent: only the cards' glass is
            // frosted, and open dropdowns may extend past their card.
            let full = layout.full;
            let bounds = Rect::new(0, 0, full.right(), full.bottom());

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                draw,
            )? {
                self.overlay_layer = Layer::Scrim;
                return Ok((false, Layer::Scrim));
            }
        }

        if let Some(card) = self.dialog_card {
            let bounds = card;
            let area = Rect::new(0, 0, bounds.width, bounds.height);
            let local = area;

            if surface.paint_frosted(
                (&self.shell.shm, &self.shell.queue, &self.frost),
                bounds,
                self.target.scale(),
                Widgets::new(text, theme, &mut self.dialog_shapes),
                |brush| operations.paint_sheet_content(brush, local, tint),
            )? {
                return Ok((true, Layer::All));
            }
        }

        // PERF: P-files-dialog-free
        surface.free_memory();
        self.dialog_shapes.clear_masks();
        Ok((false, Layer::All))
    }
}
