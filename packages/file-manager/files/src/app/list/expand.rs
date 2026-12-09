use files_core::EntryId;
use stilra_app::ui::widgets::ItemClick;

struct Item {
    id: EntryId,
    from: f32,
    to: f32,
    start: u64,
}

/// Grid captions easing open to the whole name and closed again, one entry per tile that is
/// open or moving.
#[derive(Default)]
pub(in crate::app) struct Expansion {
    items: Vec<Item>,
    busy: bool,
    /// Rows the open caption extends below its tile, for scroll range and reveal.
    pub overhang: i32,
    /// Tile whose caption was last scrolled into view.
    pub revealed: Option<(usize, i32)>,
}

impl Item {
    fn progress(&self, now: u64) -> f32 {
        let elapsed = now.saturating_sub(self.start) as f32;
        let t = (elapsed / ItemClick::RELEASE_NS as f32).min(1.0);

        self.from + (self.to - self.from) * (1.0 - (1.0 - t).powi(2))
    }

    fn finished(&self, now: u64) -> bool {
        now.saturating_sub(self.start) >= ItemClick::RELEASE_NS
    }
}

impl super::List {
    /// Time sample while any tile animates, and the row whose caption the name editor paints.
    pub fn item_state(
        &self,
        now: u64,
        editor: Option<(usize, &stilra_app::ui::TextEdit)>,
    ) -> (Option<u64>, Option<usize>) {
        let animating =
            self.click.is_some() || !self.size_fades.is_empty() || self.expansion.animating();

        (animating.then_some(now), editor.map(|(row, _)| row))
    }
}

impl Expansion {
    /// 1 when the tile's caption is fully open, 0 when closed.
    pub fn progress(&self, id: EntryId, now: Option<u64>) -> f32 {
        self.items
            .iter()
            .find(|item| item.id == id)
            .map_or(0.0, |item| item.progress(now.unwrap_or(u64::MAX)))
    }

    /// Whether any caption is still easing and needs frames.
    pub fn animating(&self) -> bool {
        self.busy
    }

    /// Open `target` and close every other caption, starting from where each now is.
    pub fn retarget(&mut self, target: Option<EntryId>, now: u64, animate: bool) {
        let start = if animate {
            now
        } else {
            now.saturating_sub(ItemClick::RELEASE_NS)
        };

        for item in &mut self.items {
            let wanted = if Some(item.id) == target { 1.0 } else { 0.0 };

            if item.to != wanted {
                item.from = item.progress(now);
                item.to = wanted;
                item.start = start;
            }
        }

        if let Some(id) = target
            && !self.items.iter().any(|item| item.id == id)
        {
            self.items.push(Item {
                id,
                from: 0.0,
                to: 1.0,
                start,
            });
        }

        self.items
            .retain(|item| !(item.to == 0.0 && item.finished(now)));
        self.busy = self.items.iter().any(|item| !item.finished(now));
    }
}
