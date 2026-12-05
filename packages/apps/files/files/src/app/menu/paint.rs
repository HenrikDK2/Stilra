use stilra_app::{
    Size,
    ui::{Brush, Painter, Rect, Text},
    wl::Error,
};

use super::{
    super::{ops_ui::paint_archiver_hint, theme::Settings, window::Window},
    MenuKind, PopupMenu,
};

impl PopupMenu {
    pub fn hover(&mut self, at: Option<(i32, i32)>) {
        if !matches!(self.kind, MenuKind::Archive(false, _)) {
            return;
        }

        let hint = at
            .and_then(|(x, y)| self.model.item_at(self.area, x, y))
            .is_some_and(|index| index < 2);

        if hint != self.archiver_hint {
            self.archiver_hint = hint;
            self.damage.add(self.hint_area());
        }
    }

    fn hint_area(&self) -> Rect {
        Rect::new(8, self.area.bottom() - 34, self.area.width - 16, 28)
    }

    pub fn paint(
        &mut self,
        window: &Window,
        text: &mut Text,
        settings: &Settings,
    ) -> Result<(), Error> {
        if !self.configured {
            return Ok(());
        }

        let area = self.area;
        let scale = self.buffer.scale();
        let size = Size::new(area.width as u32, area.height as u32);
        let (items, count) = self.items(settings.hidden);
        let hint = self.archiver_hint.then(|| self.hint_area());
        let model = &mut self.model;
        let shapes = &mut self.shapes;
        self.buffer.paint(
            (self.role.surface(), size),
            (&window.shm, &window.queue),
            &mut self.damage,
            |pixels, clip| {
                pixels.fill(0);
                let mut painter = Painter::in_region(pixels, clip, scale, shapes);
                let mut brush = Brush::new(&mut painter, text, &settings.look.theme);
                model.paint(&mut brush, area, &items[..count]);

                if let Some(hint) = hint {
                    paint_archiver_hint(&mut brush, hint);
                }
            },
        )?;
        Ok(())
    }
}
