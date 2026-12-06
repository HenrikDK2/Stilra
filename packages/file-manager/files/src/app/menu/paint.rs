use stilra_app::{
    Size,
    ui::{
        Rect, Text, Widgets,
        widgets::{Menu, MenuItem},
    },
    wl::Error,
};

use super::{
    super::{ops_ui::paint_archiver_hint, theme::Settings, window::Window},
    MenuKind, PopupMenu,
};

pub(super) const SHADOW: i32 = 8;
const PADDING: i32 = 6;
const HINT_HEIGHT: i32 = 32;

pub(super) fn height(
    kind: MenuKind,
    target: bool,
    compress: Option<MenuItem<'_>>,
    flash: bool,
) -> u32 {
    let rows = match kind {
        MenuKind::More | MenuKind::Device => 3,
        MenuKind::GridMore | MenuKind::Sort | MenuKind::Bookmark(true, _) => 4,
        MenuKind::Context(..) if target => 8,
        MenuKind::Context(..) => 4,
        MenuKind::Archive(..) => 8,
        MenuKind::Folder => 10,
        MenuKind::Place | MenuKind::Bookmark(false, _) => 2,
        MenuKind::Shortcuts => 6,
        MenuKind::OpenWith | MenuKind::Properties => 10,
    };

    let rows = rows + usize::from(compress.is_some()) + usize::from(flash);
    let hint = needs_hint(kind, compress);

    (Menu::popup().content_height(rows) + 2 * (SHADOW + PADDING) + HINT_HEIGHT * i32::from(hint))
        as u32
}

fn needs_hint(kind: MenuKind, compress: Option<MenuItem<'_>>) -> bool {
    matches!(kind, MenuKind::Archive(false, _)) || matches!(compress, Some(MenuItem::Disabled(_)))
}

impl PopupMenu {
    pub fn hover(&mut self, at: Option<(i32, i32)>) {
        let rows = self.rows();
        let changed = self.model.hover_item(rows, at);
        let missing_extract = matches!(self.kind, MenuKind::Archive(false, _));
        let missing_compress = matches!(self.compress, Some(MenuItem::Disabled(_)));

        let hint = at
            .and_then(|(x, y)| self.model.item_at(rows, x, y))
            .is_some_and(|index| {
                let (_, count) = self.items(false);
                (missing_extract && index < 2)
                    || (missing_compress
                        && index + 1 + usize::from(self.flash_row.is_some()) == count)
            });

        if changed || hint != self.archiver_hint {
            self.archiver_hint = hint;
            self.damage.add(rows);

            if needs_hint(self.kind, self.compress) {
                self.damage.add(self.hint_area());
            }
        }
    }

    pub(super) fn rows(&self) -> Rect {
        let mut rows = self.area.inset(SHADOW + PADDING);
        rows.height -= HINT_HEIGHT * i32::from(needs_hint(self.kind, self.compress));

        rows
    }

    fn hint_area(&self) -> Rect {
        let rows = self.rows();
        Rect::new(rows.x, rows.bottom() + 2, rows.width, HINT_HEIGHT - 2)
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
        let card = area.inset(SHADOW);
        let rows = self.rows();
        let size = Size::new(area.width as u32, area.height as u32);
        let (items, count) = self.items(settings.hidden);
        let hint = self.archiver_hint.then(|| self.hint_area());

        let open_with = matches!(self.kind, MenuKind::OpenWith).then(|| self.open_with.items());
        let properties =
            matches!(self.kind, MenuKind::Properties).then_some(self.properties.as_slice());
        let model = &mut self.model;
        self.buffer.paint_frosted_widgets(
            (self.role.surface(), size),
            (&window.shell.shm, &window.shell.queue),
            (
                &mut self.damage,
                Widgets::new(text, &settings.look.theme, &mut self.shapes),
            ),
            (&window.frost, &mut self.frost_region),
            |brush| {
                brush.shadowed_popover(card, 14, SHADOW);

                if let Some(properties) = properties {
                    model.paint_indexed(brush, rows, properties.len().max(1), |index| {
                        super::super::properties::item(properties, index)
                    });
                } else {
                    model.paint(brush, rows, open_with.as_deref().unwrap_or(&items[..count]));
                }

                if let Some(hint) = hint {
                    paint_archiver_hint(brush, hint);
                }
            },
        )?;
        Ok(())
    }
}
