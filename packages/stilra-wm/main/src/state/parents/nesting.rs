//! Depth and cycle validation when one surface is hung under another.

use crate::state::Surface;
use std::collections::HashMap;
use std::hash::Hash;

/// Deepest chain a client may build of one kind of link; commits, placement and input walk it.
pub(crate) const MAX_NESTING_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NestingError {
    Cycle,
    TooDeep,
}

/// Validates that hanging `child` under `parent` neither creates a cycle nor produces a tree
/// deeper than [`MAX_NESTING_DEPTH`]. `key` names a surface, `parent_of` the one it hangs from.
pub(crate) fn check_nesting<'a, K: Copy + Eq + Hash>(
    surfaces: &'a [Surface],
    child: K,
    parent: K,
    key: impl Fn(&'a Surface) -> K,
    parent_of: impl Fn(&'a Surface) -> Option<K>,
) -> Result<(), NestingError> {
    if child == parent {
        return Err(NestingError::Cycle);
    }

    // Fast path: most surfaces hang from a root and have no children yet.
    let parent_nested = surfaces
        .iter()
        .find(|s| key(s) == parent)
        .is_some_and(|s| parent_of(s).is_some());
    let has_children = surfaces.iter().any(|s| parent_of(s) == Some(child));

    if !parent_nested && !has_children {
        return Ok(());
    }

    let links = || {
        surfaces
            .iter()
            .filter_map(|s| Some((key(s), parent_of(s)?)))
    };
    let parents: HashMap<K, K> = links().collect();
    let mut depth = 1;
    let mut ancestor = parent;

    while let Some(&next) = parents.get(&ancestor) {
        if next == child {
            return Err(NestingError::Cycle);
        }

        depth = deeper(depth)?;
        ancestor = next;
    }

    if !has_children {
        return Ok(());
    }

    let mut children = HashMap::<K, Vec<K>>::new();
    for (surface, parent) in links() {
        children.entry(parent).or_default().push(surface);
    }

    let mut stack = vec![(child, depth)];
    while let Some((node, depth)) = stack.pop() {
        if let Some(nested) = children.get(&node) {
            let depth = deeper(depth)?;
            stack.extend(nested.iter().map(|&surface| (surface, depth)));
        }
    }

    Ok(())
}

fn deeper(depth: usize) -> Result<usize, NestingError> {
    if depth < MAX_NESTING_DEPTH {
        Ok(depth + 1)
    } else {
        Err(NestingError::TooDeep)
    }
}
