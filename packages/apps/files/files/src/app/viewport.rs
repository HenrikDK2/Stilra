use stilra_app::{
    ScrollView,
    ui::{Brush, Damage, Painter, Rgba, Text, Theme},
    wl::Error,
};

use stilra_time::TimeZone;

use super::{layout::Layout, list::List, window::Window};

pub(super) struct View<'a> {
    pub layout: Layout,
    pub list: &'a List,
    pub theme: &'a Theme,
    pub background: Rgba,
    pub zone: &'a TimeZone,
    pub settled: bool,
}

impl Window {
    pub fn paint_list_viewport(
        &mut self,
        view: View<'_>,
        text: &mut Text,
        damage: &mut Damage,
    ) -> Result<bool, Error> {
        let Some(viewport) = &mut self.viewport else {
            return Ok(false);
        };

        let View {
            layout,
            list,
            theme,
            background,
            zone,
            settled,
        } = view;
        let scale = self.target.scale();
        viewport.paint(
            ScrollView {
                geometry: layout.list,
                count: list.entries.visible().len(),
                scroll: list.scroll,
                hovered: list.hovered,
                settled: settled && background.alpha == 255,
            },
            (&self.shell.shm, &self.shell.queue),
            damage,
            scale,
            |pixels, clip, geometry, position| {
                pixels.fill(0);
                let mut painter = Painter::in_region(pixels, clip, scale, &mut self.shapes);
                painter.fill(clip, 0, background);
                let mut brush = Brush::new(&mut painter, text, theme);
                list.paint_at(
                    &mut brush,
                    Layout {
                        list: geometry,
                        ..layout
                    },
                    ("", None),
                    (zone, None),
                    position,
                );
            },
        )
    }
}
