use super::{
    COLOR_ENCODING, COLOR_PIPELINE, COLOR_RANGE, COLORSPACE, Card, HDR_OUTPUT_METADATA, MAX_BPC,
    VRR_ENABLED, invalid,
};

use std::io;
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

pub const PAGE_FLIP_EVENT: u32 = 1;
pub const PAGE_FLIP_ASYNC: u32 = 2;
pub const TEST_ONLY: u32 = 0x100;
pub const NONBLOCK: u32 = 0x200;
pub const ALLOW_MODESET: u32 = 0x400;

/// A scalar property validated once during setup, scoped to its DRM file.
pub struct ScalarProperty<'a> {
    card: &'a Card,
    id: u32,
}

impl Card {
    pub fn scalar_property(&self, id: u32) -> io::Result<ScalarProperty<'_>> {
        let (key, _) = self.property(id, 0)?;
        if !matches!(
            key.as_str(),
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
        ) {
            return Err(io::Error::other("unsupported atomic scalar property"));
        }
        Ok(ScalarProperty { card: self, id })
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
    pub fn set(
        &mut self,
        object: u32,
        property: &ScalarProperty<'_>,
        value: u64,
    ) -> io::Result<()> {
        if !std::sync::Arc::ptr_eq(&self.card.file, &property.card.file) {
            return Err(io::Error::other("property belongs to a different DRM file"));
        }
        let mut start = 0;
        for (i, &id) in self.objects.iter().enumerate() {
            let end = start + self.counts[i] as usize;
            if id == object {
                if let Some(j) = self.properties[start..end]
                    .iter()
                    .position(|&p| p == property.id)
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
        let mut q = Atomic {
            flags,
            count_objs: self.objects.len().try_into().map_err(|_| invalid())?,
            objs_ptr: self.objects.as_ptr() as u64,
            count_props_ptr: self.counts.as_ptr() as u64,
            props_ptr: self.properties.as_ptr() as u64,
            prop_values_ptr: self.values.as_ptr() as u64,
            user_data,
            reserved: 0,
        };
        self.card.rw(0xbc, &mut q)
    }
}
