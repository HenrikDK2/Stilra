//! Painting of the host's overlays into shm buffers.
use super::{
    host::Host,
    layout::Layout,
    paint::{self, View},
    ui::{dialog::scrim, painter::Painter},
};

use stilra_ui::{Look, Rgba, Text, wash};

/// Picker backdrop: 40% black.
pub(super) const PICKER_SCRIM: Rgba = Rgba::new(0, 0, 0, 0x66);

/// Region scrim alpha outside the rectangle: 55% dark, 48% light.
fn region_scrim(look: &Look) -> Rgba {
    let alpha = if look.light { 122 } else { 140 };

    Rgba::new(0, 0, 0, alpha)
}

/// Overlay text cache. A configured font file is used alone: the picker opens
/// on a key press, so it never pays for a system font scan.
pub(super) fn picker_text(look: &Look) -> Text {
    Text::from_look(look).without_fallback_discovery()
}

impl Host {
    pub(super) fn paint_all(&mut self) {
        self.paint_picker();
        self.paint_region();
        self.paint_color();
        self.paint_consent();
        self.paint_bind();
    }

    pub(super) fn look(&mut self) -> Look {
        self.look.get_or_insert_with(Look::load).clone()
    }

    fn paint_picker(&mut self) {
        let look = self.look();
        let text = self.text.get_or_insert_with(|| picker_text(&look));
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let Some(surface) = &mut active.surface else {
            return;
        };

        if !surface.mapped() || !link.state.feed.seen {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(surface.pixel_count(), 0);
        scrim(&mut self.pixels, PICKER_SCRIM);

        let catalog = &link.state.feed.catalog;
        let layout = Layout::new(width, height, &active.model, catalog);
        let view = View {
            model: &active.model,
            catalog,
            layout: &layout,
            images: &link.state.thumbs.images,
            hover: active.hover,
        };

        let mut painter = Painter::new(
            &mut self.pixels,
            ((width, height), surface.scale()),
            &mut self.shapes,
            text,
            &look.theme,
        );

        paint::paint(&mut painter, &view);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }

    fn paint_region(&mut self) {
        let look = self.look();
        let text = self.text.get_or_insert_with(|| picker_text(&look));
        let (Some(link), Some(active)) = (&mut self.link, &mut self.active) else {
            return;
        };

        let (Some(region), Some(surface)) = (&active.region, &mut active.region_surface) else {
            return;
        };

        if !surface.mapped() {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(surface.pixel_count(), 0);
        region.paint_scrim(&mut self.pixels, surface.scale(), region_scrim(&look));

        let mut painter = Painter::new(
            &mut self.pixels,
            ((width, height), surface.scale()),
            &mut self.shapes,
            text,
            &look.theme,
        );

        region.paint(&mut painter);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }

    pub(super) fn paint_consent(&mut self) {
        let look = self.look();
        let text = self.text.get_or_insert_with(|| picker_text(&look));
        let (Some(link), Some(consent)) = (&mut self.link, &mut self.consent) else {
            return;
        };

        let surface = &mut consent.surface;

        if !surface.mapped() {
            return;
        }

        if surface.busy() {
            surface.stale = true;
            return;
        }

        let (width, height) = surface.size;

        self.pixels.clear();
        self.pixels.resize(surface.pixel_count(), 0);
        wash(&mut self.pixels, PICKER_SCRIM);

        let mut painter = Painter::new(
            &mut self.pixels,
            ((width, height), surface.scale()),
            &mut self.shapes,
            text,
            &look.theme,
        );

        consent.consent.paint(&mut painter, width, height);

        if let Some(shm) = &link.state.globals.shm {
            surface.present(&self.pixels, shm, &link.queue.handle());
            let _ = link.connection.flush();
        }
    }
}
