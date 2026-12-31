use files_app_state::{App, Host};
use files_view::theme::Animations;
use stilra_app::ui::widgets::{CAPTION_PAD, GridView, caption_overhang, wrap_lines};

/// Pill padding below the last caption line.
const PILL_PAD: i32 = CAPTION_PAD;

pub trait GridExpandImpl {
    fn settle_expansion(&mut self, now: u64);
}

trait Local {
    fn caption_extent(
        &mut self,
        renaming: Option<usize>,
        focus: Option<(usize, files_core::EntryId)>,
    ) -> Option<(usize, usize)>;
}

impl<D: Host> GridExpandImpl for App<D> {
    /// Open the focused tile's caption (or the one being renamed), close the others, keep
    /// the overlay inside the scroll range and bring it into view when it first appears or
    /// grows. Runs before each frame; asks for frames while captions ease.
    fn settle_expansion(&mut self, now: u64) {
        let grid = self.settings.grid.active;
        let visible = self.list.entries.visible();
        let renaming = grid.then(|| self.renaming().map(|(row, _)| row)).flatten();
        let focus = grid
            .then_some(self.list.cursor)
            .flatten()
            .filter(|&row| renaming != Some(row))
            .and_then(|row| Some((row, *visible.get(row)?)))
            .filter(|&(_, id)| self.list.entries.selected(id));
        let animate = self.settings.animations == Animations::On;
        self.list
            .expansion
            .retarget(focus.map(|(_, id)| id), now, animate);

        let extent = self.caption_extent(renaming, focus);
        let overhang = extent.map_or(0, |(_, lines)| caption_overhang(lines) + PILL_PAD);
        self.list.expansion.overhang = overhang;
        self.layout.list = self.layout.list.overhang(overhang);

        let key = extent.map(|(row, lines)| (row, lines as i32));
        let changed = key != self.list.expansion.revealed;
        self.list.expansion.revealed = key;

        if let Some((row, _)) = extent
            && changed
        {
            self.list.reveal_with(row, self.layout, now, overhang);
        }

        if self.list.expansion.animating() || changed {
            self.damage.add(self.layout.list.area());
        }
    }
}

impl<D: Host> Local for App<D> {
    /// Row and wrapped line count of the caption that overlays the tiles below it.
    fn caption_extent(
        &mut self,
        renaming: Option<usize>,
        focus: Option<(usize, files_core::EntryId)>,
    ) -> Option<(usize, usize)> {
        let scale = self.window.target.scale();
        let row = renaming.or(focus.map(|(row, _)| row))?;
        let label = GridView::label_area(self.layout.list.cell(row, 0));
        let width = (label.width - 2 * stilra_app::ui::widgets::CAPTION_INSET).max(0);

        if renaming.is_some() {
            return Some((row, self.renaming_lines(label.width)?));
        }

        let name = self.list.label(focus?.1)?;

        Some((row, wrap_lines(&mut self.text, &name, width, scale).len()))
    }
}
