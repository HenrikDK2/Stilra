use stilra_app::{
    Size,
    ui::{
        Rect, Text,
        widgets::{Menu, MenuItem},
    },
    wl::Error,
};

use super::{
    super::{ops_ui::paint_archiver_hint, theme::Settings, window::Window},
    MenuKind, PopupMenu,
};

pub(super) fn height(
    kind: MenuKind,
    target: bool,
    compress: Option<MenuItem<'_>>,
    flash: bool,
) -> u32 {
    let rows = match kind {
        MenuKind::More => 108,
        MenuKind::GridMore | MenuKind::Sort => 136,
        MenuKind::Context if target => 230,
        MenuKind::Context => 136,
        MenuKind::Archive(true, _) => 236,
        MenuKind::Archive(false, _) => 268,
        MenuKind::Folder => 288,
        MenuKind::Device => 108,
        MenuKind::Place | MenuKind::Bookmark(false, _) => 76,
        MenuKind::Bookmark(true, _) => 136,
        MenuKind::Shortcuts => 204,
        MenuKind::OpenWith | MenuKind::Properties => 320,
    };

    let compression = match compress {
        None => 0,
        Some(MenuItem::Disabled(_)) if !matches!(kind, MenuKind::Archive(false, _)) => 64,
        Some(_) => 32,
    };

    rows + compression + 32 * u32::from(flash)
}

impl PopupMenu {
    pub fn hover(&mut self, at: Option<(i32, i32)>) {
        let missing_extract = matches!(self.kind, MenuKind::Archive(false, _));
        let missing_compress = matches!(self.compress, Some(MenuItem::Disabled(_)));

        if !missing_extract && !missing_compress {
            return;
        }

        let hint = at
            .and_then(|(x, y)| self.model.item_at(self.area, x, y))
            .is_some_and(|index| {
                let (_, count) = self.items(false);
                (missing_extract && index < 2)
                    || (missing_compress
                        && index + 1 + usize::from(self.flash_row.is_some()) == count)
            });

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
        let size = Size::new(area.width as u32, area.height as u32);
        let (items, count) = self.items(settings.hidden);
        let hint = self.archiver_hint.then(|| self.hint_area());

        let open_with = matches!(self.kind, MenuKind::OpenWith).then(|| self.open_with.items());
        let properties =
            matches!(self.kind, MenuKind::Properties).then_some(self.properties.as_slice());
        let model = &mut self.model;
        self.buffer.paint_widgets(
            (self.role.surface(), size),
            (&window.shell.shm, &window.shell.queue),
            &mut self.damage,
            (text, &settings.look.theme, &mut self.shapes),
            |brush| {
                if properties.is_some() || open_with.is_some() {
                    Menu::paint_card(brush, area, false);
                }

                if let Some(rows) = properties {
                    model.paint_indexed(brush, area, rows.len().max(1), |index| {
                        super::super::properties::item(rows, index)
                    });
                } else {
                    model.paint(brush, area, open_with.as_deref().unwrap_or(&items[..count]));
                }

                if let Some(hint) = hint {
                    paint_archiver_hint(brush, hint);
                }
            },
        )?;
        Ok(())
    }
}
