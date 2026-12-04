use super::Device;
use super::ffi::*;
use std::io::Result;
use std::ptr::{from_mut, from_ref};
#[derive(Clone, Copy, Debug)]
pub enum Format {
    XR24,
    AR24,
    XR30,
    AR30,
}

#[derive(Clone, Copy, Debug)]
pub struct Modifier {
    pub value: u64,
    pub planes: u32,
    /// Sampled image import via DMA_BUF.
    pub importable: bool,
    /// Color attachment image export via DMA_BUF.
    pub exportable: bool,
}

impl Format {
    pub(super) fn raw(self) -> u32 {
        match self {
            Format::XR24 | Format::AR24 => 44,
            Format::XR30 | Format::AR30 => 58,
        }
    }
}

impl Device {
    pub(super) fn modifier_properties(&self, format: u32) -> Vec<DrmFormatModifierPropertiesEXT> {
        let mut list = DrmFormatModifierPropertiesListEXT::default();
        let mut props = FormatProperties2 {
            p_next: from_mut(&mut list).cast(),
            ..Default::default()
        };
        // SAFETY: count query; output chain lives through both calls.
        unsafe {
            (self.instance.f.formats)(self.physical, format, &mut props);
        }
        let mut items = vec![
            DrmFormatModifierPropertiesEXT::default();
            list.drm_format_modifier_count as usize
        ];
        list.p_drm_format_modifier_properties = items.as_mut_ptr();
        props.p_next = from_mut(&mut list).cast();
        // SAFETY: list points to count entries. Driver writes at most that many.
        unsafe {
            (self.instance.f.formats)(self.physical, format, &mut props);
        }
        items.truncate(list.drm_format_modifier_count as usize);
        items
    }

    /// Transfer-source modifiers supported by the external host copier.
    pub fn copy_modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        if !self.copy_supported {
            return Ok(Vec::new());
        }
        let mut mods = self.modifiers(format)?;
        for m in &mut mods {
            m.importable = self.features(format.raw(), m.value, 1)? & 4 != 0;
        }
        mods.retain(|m| m.importable && (1..=4).contains(&m.planes));
        Ok(mods)
    }

    pub fn modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        let format = format.raw();
        self.modifier_properties(format)
            .iter()
            .map(|m| {
                Ok(Modifier {
                    value: m.drm_format_modifier,
                    planes: m.drm_format_modifier_plane_count,
                    importable: self.features(format, m.drm_format_modifier, 4)? & 4 != 0,
                    exportable: self.features(format, m.drm_format_modifier, 16)? & 2 != 0,
                })
            })
            .collect()
    }

    pub(super) fn features(&self, format: u32, modifier: u64, usage: u32) -> Result<u32> {
        Ok(self.image_support(format, modifier, usage)?.0)
    }

    pub(super) fn image_support(
        &self,
        format: u32,
        modifier: u64,
        usage: u32,
    ) -> Result<(u32, Extent3D)> {
        let drm = PhysicalDeviceImageDrmFormatModifierInfoEXT {
            drm_format_modifier: modifier,
            ..Default::default()
        };
        let ext = PhysicalDeviceExternalImageFormatInfo {
            p_next: from_ref(&drm).cast(),
            handle_type: 512,
            ..Default::default()
        };
        let info = PhysicalDeviceImageFormatInfo2 {
            p_next: from_ref(&ext).cast(),
            format,
            image_type: 1,
            tiling: 1000158000,
            usage,
            ..Default::default()
        };
        let mut external = ExternalImageFormatProperties::default();
        let mut props = ImageFormatProperties2 {
            p_next: from_mut(&mut external).cast(),
            ..Default::default()
        };
        // SAFETY: valid single-plane color format, 2D image query, live input and output chains.
        let result = unsafe { (self.instance.f.image)(self.physical, &info, &mut props) };
        if result == -11 {
            return Ok((0, Extent3D::default()));
        } // VK_ERROR_FORMAT_NOT_SUPPORTED
        super::check(result, "vkGetPhysicalDeviceImageFormatProperties2")?;
        Ok((
            external.external_memory_properties.external_memory_features,
            props.image_format_properties.max_extent,
        ))
    }
}
