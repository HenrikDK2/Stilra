use crate::{
    Screen,
    rail::drop::Item,
    rail::widgets::{TILE_HEIGHT, TILE_PITCH},
    render::paint::RAIL_WIDTH,
};

use stilra_ui::Rect;

impl Screen {
    pub(crate) fn dock_slot(&self, at: (i32, i32), key: &str) -> Option<(usize, Option<usize>)> {
        let rail = self.rail.as_ref()?;
        let count = rail.plan.apps.len();
        let source = rail.plan.apps.iter().position(|app| app.key == key);
        let limit = rail.dock_limit();
        let visible = rail.widgets[rail.dock_start()..rail.dock_start() + count]
            .iter()
            .take_while(|widget| !widget.invisible())
            .count();
        let source = source.filter(|source| *source < visible);
        let pins = rail.plan.apps[..visible]
            .iter()
            .filter(|app| app.bookmarked && app.key != key)
            .count();
        let visible_end = rail.dock_top + visible as i32 * TILE_PITCH;
        let hit_end = visible_end + TILE_PITCH;
        let layout_end = visible_end + i32::from(source.is_none()) * TILE_PITCH;

        if self.drawer.is_some()
            || !(0..RAIL_WIDTH).contains(&at.0)
            || !(rail.dock_top - 4..hit_end.min(limit)).contains(&at.1)
            || layout_end - (TILE_PITCH - TILE_HEIGHT) > limit
        {
            return None;
        }

        let slot = (at.1 - rail.dock_top + TILE_PITCH / 2).max(0) as usize / TILE_PITCH as usize;
        let slot = slot - usize::from(source.is_some_and(|source| source < slot));

        Some((slot.min(pins), source))
    }

    pub(crate) fn open_dock_gap(
        &mut self,
        slot: usize,
        source: Option<usize>,
        item: &Item,
        monotonic_now_ns: u64,
        motion: crate::config::DockMotion,
    ) {
        let Some(rail) = &self.rail else { return };
        let preview = &mut self.dock_preview;

        if source != preview.gap.source() {
            for index in source.into_iter().chain(preview.gap.source()) {
                if index < rail.plan.apps.len() {
                    let mut bounds = rail.widgets[rail.dock_start() + index].paint_bounds();
                    bounds.y += preview.gap.offset(index);
                    self.reflow.expose(bounds);
                }
            }
        }

        let animate = motion == crate::config::DockMotion::Animate;
        preview.animate = animate;
        preview.gap.target(
            rail.plan.apps.len(),
            TILE_PITCH,
            Some((slot, source)),
            monotonic_now_ns,
            animate,
        );

        if preview.art.is_none() {
            preview.art = Some(item.art());
        }
    }

    pub(crate) fn close_dock_gap(&mut self, monotonic_now_ns: u64) {
        let preview = &mut self.dock_preview;
        let Some(rail) = &self.rail else { return };

        if preview.gap.idle() {
            return;
        }

        if let Some(source) = preview.gap.source()
            && let Some(widget) = rail.widgets.get(rail.dock_start() + source)
        {
            self.reflow.expose(widget.paint_bounds());
        }

        preview.gap.target(
            rail.plan.apps.len(),
            TILE_PITCH,
            None,
            monotonic_now_ns,
            preview.animate,
        );
        preview.art = None;
    }

    pub(crate) fn settle_dock_gap(&mut self, monotonic_now_ns: u64) {
        let preview = &mut self.dock_preview;

        if let Some(art) = &mut preview.art
            && art.show_add_badge
        {
            art.show_add_badge = false;

            if let Some(ghost) = preview.ghost {
                self.reflow.expose(ghost);
            }
        }

        preview.gap.settle(monotonic_now_ns);
    }

    pub(crate) fn reset_dock_gap(&mut self) {
        let Some(rail) = &self.rail else { return };
        let count = rail.plan.apps.len();

        if let Some(ghost) = self.dock_preview.ghost {
            self.reflow.expose(ghost);
        }

        self.close_dock_gap(0);
        self.dock_preview.gap.advance(u64::MAX);
        self.damage_dock_offsets(count);
        self.dock_preview = Default::default();
    }

    pub(crate) fn sample_dock_gap(&mut self, monotonic_now_ns: u64) -> Option<u64> {
        let rail = self.rail.as_ref()?;
        let count = rail.plan.apps.len();
        let preview = &mut self.dock_preview;

        if preview.gap.idle() && preview.ghost.is_none() {
            return None;
        }

        let monotonic_deadline_ns = preview.gap.advance(monotonic_now_ns);
        let first = Rect::new(14, rail.dock_top, 44, TILE_HEIGHT);
        let ghost = preview.gap.ghost(first, TILE_PITCH);

        if ghost != preview.ghost {
            for rect in preview.ghost.into_iter().chain(ghost) {
                self.reflow.expose(rect);
            }

            preview.ghost = ghost;
        }

        self.damage_dock_offsets(count);

        monotonic_deadline_ns
    }

    fn damage_dock_offsets(&mut self, count: usize) {
        let Some(rail) = &self.rail else { return };
        let preview = &self.dock_preview;

        for index in 0..count {
            let widget = &rail.widgets[rail.dock_start() + index];
            let before = preview.gap.previous(index);
            let after = preview.gap.offset(index);

            if before != after && !widget.invisible() {
                for offset in [before, after] {
                    let mut bounds = widget.paint_bounds();
                    bounds.y += offset;
                    self.reflow.expose(bounds);
                }
            }
        }
    }
}
