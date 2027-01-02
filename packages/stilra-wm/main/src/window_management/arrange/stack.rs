//! Which floating root each surface stacks under.
use crate::state::State;
use wm_commit_intake::surface_scale::SurfaceScaleSurface;

pub(super) trait StackRootState {
    fn update_stack_roots(&mut self);
}

impl StackRootState for State {
    fn update_stack_roots(&mut self) {
        let mut floating = std::mem::take(&mut self.scratch.arrange.floating);
        floating.clear();
        floating.extend(self.model.stack());
        if floating.is_empty() {
            for s in &mut self.surfaces {
                s.order.root = None;
            }
        } else if self.surfaces.iter().any(crate::state::Surface::is_child) {
            let mut index = std::mem::take(&mut self.scratch.arrange.parents);
            index.rebuild(&self.surfaces);
            for i in 0..self.surfaces.len() {
                let root = self.surfaces[index.root(&self.surfaces, i)].id;
                self.surfaces[i].order.root = floating.contains(&root).then_some(root);
            }
            self.scratch.arrange.parents = index;
        } else {
            for s in &mut self.surfaces {
                s.order.root = floating.contains(&s.id).then_some(s.id);
            }
        }
        self.scratch.arrange.floating = floating;
    }
}
