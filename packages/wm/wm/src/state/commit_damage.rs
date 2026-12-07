use super::*;

impl State {
    pub(super) fn damage_committed_surface(&mut self, index: usize) {
        let s = &self.surfaces[index];

        if self.anim.overview.visible() && s.rect.is_none() && !s.damage.is_empty() {
            self.dirty.add(self.bounds());
        }

        if self.effects_enabled {
            if s.rect.is_some() {
                let buffer = s.buffer_rect();

                for r in s.damage.iter() {
                    let area = Rect::new(
                        buffer.x.saturating_add(r.x),
                        buffer.y.saturating_add(r.y),
                        r.w,
                        r.h,
                    )
                    .clip(s.content());
                    self.dirty.add(area);
                    self.backdrop.damage(s.id, area, &mut self.dirty);
                }
            }
        } else {
            crate::render::visibility::project(
                &mut self.dirty,
                &self.surfaces,
                index,
                self.model.stack().next().is_some(),
                self.capture.exclude.hidden(),
            );
        }
    }
}
