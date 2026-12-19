//! Depth and cycle validation when attaching a subsurface under a parent.

use super::MAX_SUBSURFACE_DEPTH;
use crate::state::Surface;
use std::collections::HashMap;
use wayland_server::{Resource, backend::ObjectId, protocol::wl_surface::WlSurface};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AttachmentError {
    Cycle,
    TooDeep,
}

/// Validates that attaching `surface` as a child of `parent` neither creates a cycle
/// nor produces a subsurface tree deeper than [`MAX_SUBSURFACE_DEPTH`].
pub(super) fn validate_attachment(
    surfaces: &[Surface],
    surface: &WlSurface,
    parent: &WlSurface,
) -> Result<(), AttachmentError> {
    let mut ancestor = Some(parent);
    let mut ancestor_depth = 0usize;

    while let Some(current) = ancestor {
        if current == surface {
            return Err(AttachmentError::Cycle);
        }

        ancestor_depth += 1;

        if ancestor_depth > MAX_SUBSURFACE_DEPTH {
            return Err(AttachmentError::TooDeep);
        }

        // perf-ok: ancestors of one new subsurface, bounded by MAX_SUBSURFACE_DEPTH.
        ancestor = surfaces
            .iter()
            .find(|w| &w.obj == current)
            .and_then(|w| w.sub.as_ref())
            .map(|r| &r.parent);
    }

    // Fast path: most newly attached subsurfaces have no children yet.
    let has_children = surfaces
        .iter()
        .any(|w| w.sub.as_ref().is_some_and(|r| r.parent == *surface));

    if !has_children {
        return Ok(());
    }

    let mut children = HashMap::<ObjectId, Vec<usize>>::new();
    for (index, candidate) in surfaces.iter().enumerate() {
        if let Some(sub) = &candidate.sub {
            children.entry(sub.parent.id()).or_default().push(index);
        }
    }

    let mut stack = vec![(surface.id(), ancestor_depth)];
    while let Some((node, depth)) = stack.pop() {
        let Some(child_indices) = children.get(&node) else {
            continue;
        };

        let next_depth = depth + 1;
        if next_depth > MAX_SUBSURFACE_DEPTH {
            return Err(AttachmentError::TooDeep);
        }

        for &index in child_indices {
            stack.push((surfaces[index].obj.id(), next_depth));
        }
    }

    Ok(())
}

#[cfg(feature = "unit-tests")]
#[path = "depth_tests.rs"]
mod depth_tests;
