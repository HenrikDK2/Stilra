use wm_state::State;
use wm_window::overview::OverviewState as _;

/// `State` operations of this module.
pub trait DamageStateOps {
    fn damage_committed_surface(&mut self, index: usize);
}

impl DamageStateOps for State {
    fn damage_committed_surface(&mut self, index: usize) {
        let s = &self.surfaces[index];

        // The cards show mapped windows of hidden workspaces.
        let on_card = s.mapped && s.rect.is_none() && !s.damage.is_empty();

        if on_card && self.render.anim.overview.visible() {
            self.damage_overview();
        }

        let s = &self.surfaces[index];

        if self.render.effects_enabled || s.visual.is_some() {
            wm_state::picture::project_damage(s, |rect| self.dirty.add(rect));
        } else {
            wm_render::visibility::project(
                &mut self.dirty,
                &self.surfaces,
                index,
                self.model.stack().next().is_some(),
                self.capture.exclude.hidden(),
            );
        }
    }
}
