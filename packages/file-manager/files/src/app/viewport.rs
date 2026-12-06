use stilra_app::{
    ScrollView,
    ui::{Damage, Rgba, Text, Theme, Widgets},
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
    pub fn scroll_list(&mut self, layout: Layout, list: &List) {
        let highlight = list
            .hovered
            .map(|index| layout.list.cell(index, list.scroll));
        self.target
            .scroll_region(layout.list.area(), list.scroll, highlight);
    }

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
        let mut widgets = Widgets::new(text, theme, &mut self.shapes);
        viewport.paint(
            ScrollView {
                geometry: layout.list,
                count: list.entries.visible().len(),
                scroll: list.scroll,
                hovered: list.hovered,
                settled,
            },
            (&self.shell.shm, &self.shell.queue),
            damage,
            scale,
            |pixels, clip, geometry, position| {
                pixels.fill(0);
                widgets.draw(pixels, clip, scale, |brush| {
                    brush.painter.fill(clip, 0, background);
                    list.paint_at(
                        brush,
                        Layout {
                            list: geometry,
                            ..layout
                        },
                        ("", None),
                        (zone, None, None),
                        position,
                    );
                });
            },
        )
    }
}
