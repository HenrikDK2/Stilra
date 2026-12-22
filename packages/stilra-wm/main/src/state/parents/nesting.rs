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

    let mut depth = 1;
    let mut index = surfaces.iter().position(|s| key(s) == parent);

    while let Some(ancestor) = index
        && let Some(next) = parent_of(&surfaces[ancestor])
    {
        if next == child {
            return Err(NestingError::Cycle);
        }

        depth = deeper(depth)?;
        // Clients create parents before children, so searching backwards from the child
        // passes over the surfaces about once for a whole chain.
        let (before, after) = surfaces.split_at(ancestor);
        index = before
            .iter()
            .rposition(|s| key(s) == next)
            .or_else(|| Some(ancestor + after.iter().position(|s| key(s) == next)?));
    }

    // Fast path: most surfaces have no children when they get a parent.
    if !surfaces.iter().any(|s| parent_of(s) == Some(child)) {
        return Ok(());
    }

    let mut children = HashMap::<K, Vec<K>>::new();
    for surface in surfaces {
        if let Some(parent) = parent_of(surface) {
            children.entry(parent).or_default().push(key(surface));
        }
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
