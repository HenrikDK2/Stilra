//! Apply a committed sibling permutation without repeated list searches or shifts.
use super::{Resource, State, Tree};
use std::collections::HashMap;

impl State {
    pub(in super::super) fn apply_tree_layout(&mut self, tree: &Tree) {
        if tree.layout.is_empty() {
            return self.position_children();
        }
        let mut index: HashMap<_, _> = self
            .surfaces
            .iter()
            .enumerate()
            .map(|(i, s)| (s.obj.id(), i))
            .collect();
        let mut order = Vec::new();
        let mut slots = Vec::new();
        for group in tree.layout.chunk_by(|a, b| a.parent == b.parent) {
            let parent = &group[0].parent;
            let Some(&origin) = index.get(parent) else {
                continue;
            };
            order.clear();
            slots.clear();
            for layout in group {
                let Some(&i) = index.get(&layout.child.id()) else {
                    continue;
                };
                let Some(sub) = self.surfaces[i].sub.as_mut() else {
                    continue;
                };
                if sub.role.id() != layout.role {
                    continue;
                }
                if let Some(offset) = layout.offset {
                    sub.offset = offset;
                }
                if let Some(rank) = layout.rank {
                    slots.push(i);
                    order.push((rank, layout.child.id()));
                }
            }
            if order.is_empty() {
                continue;
            }
            slots.push(origin);
            order.push((0, parent.clone()));
            slots.sort_unstable();
            order.sort_unstable_by_key(|(rank, _)| *rank);
            // Permute the occupied slots, leaving other surface trees in place.
            for (&target, (_, id)) in slots.iter().zip(&order) {
                let from = index[id];
                if from == target {
                    continue;
                }
                for i in [from, target] {
                    if let Some(rect) = self.surfaces[i].rect {
                        self.dirty.add(rect);
                    }
                }
                index.insert(self.surfaces[target].obj.id(), from);
                index.insert(id.clone(), target);
                self.surfaces.swap(from, target);
            }
        }

        self.position_children();
    }
}
