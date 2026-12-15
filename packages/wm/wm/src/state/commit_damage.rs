use super::*;

impl State {
    pub(crate) fn damage_committed_surface(&mut self, index: usize) {
        let s = &self.surfaces[index];

        if self.render.anim.overview.visible() && s.rect.is_none() && !s.damage.is_empty() {
            self.dirty.add(self.bounds());
        }

        if self.render.effects_enabled || s.visual.is_some() {
            crate::render::animated::project_damage(s, |rect| self.dirty.add(rect));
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
