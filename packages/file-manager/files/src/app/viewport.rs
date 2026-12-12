use stilra_app::{
    ScrollView,
    ui::{Damage, Rect, Rgba, Text, Theme, Widgets},
    wl::Error,
};

use super::{
    layout::Layout,
    list::{Dates, List},
    window::Window,
};

pub(super) struct View<'a> {
    pub layout: Layout,
    pub list: &'a List,
    pub theme: &'a Theme,
    pub background: Rgba,
    pub dates: Dates<'a>,
    pub cursor: Option<usize>,
    pub settled: bool,
}

impl Window {
    pub fn prepare_list_paint(
        &mut self,
        view: View<'_>,
        text: &mut Text,
        damage: &mut Damage,
        copy: bool,
    ) -> Result<bool, Error> {
        let (layout, list) = (view.layout, view.list);
        let viewport = self.paint_list_viewport(view, text, damage)?;

        if viewport && damage.is_empty() {
            damage.add(Rect::new(0, 0, 1, 1));
        } else if !viewport && copy {
            self.scroll_list(layout, list);
        }

        Ok(viewport)
    }

    fn scroll_list(&mut self, layout: Layout, list: &List) {
        let highlight = list
            .hovered
            .map(|index| layout.list.cell(index, list.scroll));
        self.target
            .scroll_region(layout.list.area(), list.scroll, highlight);
    }

    fn paint_list_viewport(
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
            dates,
            cursor,
            settled,
        } = view;
        let scale = self.target.scale();
        let background = background.premultiplied_argb();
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
                pixels.fill(background);
                widgets.draw(pixels, clip, scale, |brush| {
                    list.paint_at(
                        brush,
                        Layout {
                            list: geometry,
                            ..layout
                        },
                        ("", None),
                        (dates, None, None),
                        (position.0, position.1, cursor),
                    );
                });
            },
        )
    }
}
