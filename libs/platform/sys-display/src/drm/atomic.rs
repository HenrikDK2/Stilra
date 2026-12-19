use super::{
    COLOR_ENCODING, COLOR_PIPELINE, COLOR_RANGE, COLORSPACE, Card, HDR_OUTPUT_METADATA,
    LINK_STATUS, MAX_BPC, VRR_ENABLED, invalid,
};

use std::io;

/// drm/drm.h `DRM_IOCTL_MODE_ATOMIC` request number passed to `Card::rw`.
const DRM_IOCTL_MODE_ATOMIC_NR: usize = 0xbc;

/// drm/drm_mode.h, struct drm_mode_atomic.
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct Atomic {
    flags: u32,
    count_objs: u32,
    objs_ptr: u64,
    count_props_ptr: u64,
    props_ptr: u64,
    prop_values_ptr: u64,
    reserved: u64,
    user_data: u64,
}

/// drm/drm_mode.h `DRM_MODE_PAGE_FLIP_EVENT`: queue a flip event carrying `user_data`.
pub const PAGE_FLIP_EVENT: u32 = 1;
/// drm/drm_mode.h `DRM_MODE_PAGE_FLIP_ASYNC`: flip without waiting for vblank.
pub const PAGE_FLIP_ASYNC: u32 = 2;
/// drm/drm_mode.h `DRM_MODE_ATOMIC_TEST_ONLY`: validate without applying.
pub const TEST_ONLY: u32 = 0x100;
/// drm/drm_mode.h `DRM_MODE_ATOMIC_NONBLOCK`: return before the commit completes.
pub const NONBLOCK: u32 = 0x200;
/// drm/drm_mode.h `DRM_MODE_ATOMIC_ALLOW_MODESET`: permit a full modeset.
pub const ALLOW_MODESET: u32 = 0x400;

/// A scalar property validated once during setup, scoped to its DRM file.
pub struct ScalarProperty {
    card: Card,
    id: u32,
}

/// Whether `key` is an atomic property the compositor sets as a plain scalar value.
fn is_scalar_property(key: &str) -> bool {
    matches!(
        key,
        "ACTIVE"
            | "GAMMA_LUT"
            | "DEGAMMA_LUT"
            | "CTM"
            | "MODE_ID"
            | "CRTC_ID"
            | "FB_ID"
            | "CRTC_X"
            | "CRTC_Y"
            | "CRTC_W"
            | "CRTC_H"
            | "SRC_X"
            | "SRC_Y"
            | "SRC_W"
            | "SRC_H"
            | "rotation"
            | "alpha"
            | "zpos"
            | "pixel blend mode"
            | "IN_FENCE_FD"
            | "FB_DAMAGE_CLIPS"
            | VRR_ENABLED
            | HDR_OUTPUT_METADATA
            | COLORSPACE
            | MAX_BPC
            | COLOR_PIPELINE
            | COLOR_ENCODING
            | COLOR_RANGE
            | LINK_STATUS
    )
}

impl Card {
    /// Validate that property `id` is one the compositor sets as a plain scalar value.
    pub fn scalar_property(&self, id: u32) -> io::Result<ScalarProperty> {
        let (key, _) = self.property(id, 0)?;

        if !is_scalar_property(&key) {
            return Err(io::Error::other("unsupported atomic scalar property"));
        }
        Ok(ScalarProperty {
            card: self.clone(),
            id,
        })
    }

    pub fn atomic_request(&self) -> AtomicRequest {
        AtomicRequest {
            card: self.clone(),
            objects: vec![],
            counts: vec![],
            properties: vec![],
            values: vec![],
        }
    }
}

/// Property assignments for one atomic commit, in the kernel's grouped layout.
///
/// Invariant: `objects` and `counts` have equal length, `properties` and `values` have
/// equal length, and object `objects[i]` owns the `counts[i]` consecutive entries of
/// `properties` and `values` after those of all earlier objects.
#[derive(Clone)]
pub struct AtomicRequest {
    card: Card,
    objects: Vec<u32>,
    counts: Vec<u32>,
    properties: Vec<u32>,
    values: Vec<u64>,
}

impl AtomicRequest {
    /// Replacing a value in an existing request and submitting it are allocation-free.
    pub fn set(&mut self, object: u32, property: &ScalarProperty, value: u64) -> io::Result<()> {
        if !std::sync::Arc::ptr_eq(&self.card.file, &property.card.file) {
            return Err(io::Error::other("property belongs to a different DRM file"));
        }

        // Find the object's group; update its entry or append one at the group end.
        let mut start = 0;

        for (i, &id) in self.objects.iter().enumerate() {
            let end = start + self.counts[i] as usize;

            if id == object {
                if let Some(j) = self.properties[start..end]
                    .iter()
                    .position(|&existing| existing == property.id)
                {
                    self.values[start + j] = value
                } else {
                    self.counts[i] = self.counts[i].checked_add(1).ok_or_else(invalid)?;
                    self.properties.insert(end, property.id);
                    self.values.insert(end, value);
                }

                return Ok(());
            }

            start = end;
        }

        self.objects.push(object);
        self.counts.push(1);
        self.properties.push(property.id);
        self.values.push(value);

        Ok(())
    }

    pub fn commit(&self, flags: u32, user_data: u64) -> io::Result<()> {
        let mut request = Atomic {
            flags,
            count_objs: self.objects.len().try_into().map_err(|_| invalid())?,
            objs_ptr: self.objects.as_ptr() as u64,
            count_props_ptr: self.counts.as_ptr() as u64,
            props_ptr: self.properties.as_ptr() as u64,
            prop_values_ptr: self.values.as_ptr() as u64,
            user_data,
            reserved: 0,
        };

        self.card.rw(DRM_IOCTL_MODE_ATOMIC_NR, &mut request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_property_allowlist_includes_link_status_and_dpms_properties() {
        for name in [
            "ACTIVE",
            "MODE_ID",
            "CRTC_ID",
            "FB_ID",
            VRR_ENABLED,
            HDR_OUTPUT_METADATA,
            COLORSPACE,
            MAX_BPC,
            LINK_STATUS,
        ] {
            assert!(is_scalar_property(name), "{name} must be allowed");
        }
        assert!(!is_scalar_property("DPMS"));
        assert!(!is_scalar_property("EDID"));
        assert!(!is_scalar_property(""));
    }
}
