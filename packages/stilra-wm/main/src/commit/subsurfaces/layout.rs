//! Commit a whole sibling branch as a unit, including below-parent descendants.
use super::Resource;
use super::State;
use super::Tree;
use crate::handlers::surface::subcompositor::place::PlaceState as _;
use std::collections::HashMap;
use std::collections::HashSet;

// The attachment check bounds recursion by MAX_NESTING_DEPTH.
fn flatten(root: usize, branches: &HashMap<usize, Vec<usize>>, order: &mut Vec<usize>) {
    if let Some(children) = branches.get(&root) {
        for &child in children {
            if child == root {
                order.push(root);
            } else {
                flatten(child, branches, order);
            }
        }
    } else {
        order.push(root);
    }
}

/// `State` operations of this module.
pub(crate) trait SubsurfacesLayoutStateOps {
    fn apply_tree_layout(&mut self, tree: &Tree);
}

impl SubsurfacesLayoutStateOps for State {
    fn apply_tree_layout(&mut self, tree: &Tree) {
        if tree.layout.is_empty() {
            return self.position_children();
        }
        let index: HashMap<_, _> = self
            .surfaces
            .iter()
            .enumerate()
            .map(|(i, s)| (s.obj.id(), i))
            .collect();
        let mut ranks = HashMap::new();
        let mut placed = HashSet::new();
        for layout in &tree.layout {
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
            if let Some(rank) = layout.rank
                && let Some(&parent) = index.get(&layout.parent)
            {
                placed.insert(parent);
                ranks.insert(i, rank);
            }
        }
        if !placed.is_empty() {
            let parents: Vec<_> = self
                .surfaces
                .iter()
                .map(|s| index.get(&s.sub.as_ref()?.parent.id()).copied())
                .collect();
            self.reorder_branches(branch_order(&parents, &placed, &ranks));
        }
        self.position_children();
    }
}

trait SubsurfacesLayoutStateLocal {
    fn reorder_branches(&mut self, order: Vec<usize>);
}

impl SubsurfacesLayoutStateLocal for State {
    fn reorder_branches(&mut self, order: Vec<usize>) {
        let mut destination = vec![0; order.len()];
        for (target, original) in order.into_iter().enumerate() {
            destination[original] = target;
            if original != target
                && let Some(rect) = self.surfaces[original].rect
            {
                self.dirty.add(rect);
            }
        }
        for i in 0..destination.len() {
            while destination[i] != i {
                let target = destination[i];
                self.surfaces.swap(i, target);
                destination.swap(i, target);
            }
        }
    }
}

fn branch_order(
    parents: &[Option<usize>],
    placed: &HashSet<usize>,
    ranks: &HashMap<usize, isize>,
) -> Vec<usize> {
    let mut branches = HashMap::new();
    for (child, parent) in parents.iter().enumerate() {
        if let Some(parent) = *parent {
            branches
                .entry(parent)
                .or_insert_with(|| vec![parent])
                .push(child);
        }
    }
    let mut roots = HashSet::new();
    for (&parent, children) in &mut branches {
        if placed.contains(&parent) {
            let mut root = parent;
            while let Some(ancestor) = parents[root] {
                root = ancestor;
            }
            roots.insert(root);
            // Children attached after this snapshot start above existing siblings.
            children.sort_by_key(|&i| {
                if i == parent {
                    0
                } else {
                    ranks.get(&i).copied().unwrap_or(isize::MAX)
                }
            });
        } else {
            // Preserve existing positions on either side of every untouched parent.
            children.sort_unstable();
        }
    }
    let mut order = Vec::with_capacity(parents.len());
    for i in 0..parents.len() {
        let mut root = i;
        while let Some(ancestor) = parents[root] {
            root = ancestor;
        }
        if !roots.contains(&root) {
            order.push(i);
        } else if root == i {
            flatten(i, &branches, &mut order);
        }
    }
    order
}
