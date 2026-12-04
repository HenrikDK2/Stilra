use super::Device;
use super::ffi::*;
use std::io::Result;
use std::ptr::{from_mut, from_ref};

/// `VK_FORMAT_B8G8R8A8_UNORM`, memory layout of DRM `XRGB8888` / `ARGB8888`.
const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;

/// `VK_FORMAT_A2R10G10B10_UNORM_PACK32`, layout of DRM `XRGB2101010` / `ARGB2101010`.
const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;

/// `VK_IMAGE_USAGE_TRANSFER_SRC_BIT`.
const USAGE_TRANSFER_SRC: u32 = 0x1;

/// `VK_IMAGE_USAGE_SAMPLED_BIT`.
const USAGE_SAMPLED: u32 = 0x4;

/// `VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT`.
const USAGE_COLOR_ATTACHMENT: u32 = 0x10;

/// `VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT`.
const MEMORY_FEATURE_EXPORTABLE: u32 = 0x2;

/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
const MEMORY_FEATURE_IMPORTABLE: u32 = 0x4;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT`.
const MEMORY_HANDLE_DMA_BUF: u32 = 0x200;

/// `VK_IMAGE_TYPE_2D`.
const VK_IMAGE_TYPE_2D: u32 = 1;

/// `VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT`.
const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1000158000;

/// `VK_ERROR_FORMAT_NOT_SUPPORTED`.
const VK_ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;

/// DRM fourcc formats the renderer handles; names follow `drm_fourcc.h`.
#[derive(Clone, Copy, Debug)]
pub enum Format {
    XR24,
    AR24,
    XR30,
    AR30,
}

/// DRM format modifier and its dma-buf capabilities for one format.
#[derive(Clone, Copy, Debug)]
pub struct Modifier {
    /// `DRM_FORMAT_MOD_*` value.
    pub value: u64,
    /// Memory planes the modifier uses.
    pub planes: u32,
    /// Sampled image import via DMA_BUF.
    pub importable: bool,
    /// Color attachment image export via DMA_BUF.
    pub exportable: bool,
}

impl Format {
    /// Matching `VkFormat` value.
    pub(super) fn raw(self) -> u32 {
        match self {
            Format::XR24 | Format::AR24 => VK_FORMAT_B8G8R8A8_UNORM,
            Format::XR30 | Format::AR30 => VK_FORMAT_A2R10G10B10_UNORM_PACK32,
        }
    }
}

impl Device {
    /// All DRM format modifiers the driver reports for `format`, via the two-call
    /// `VkDrmFormatModifierPropertiesListEXT` query.
    pub(super) fn modifier_properties(&self, format: u32) -> Vec<DrmFormatModifierPropertiesEXT> {
        let mut list = DrmFormatModifierPropertiesListEXT::default();
        let mut props = FormatProperties2 {
            p_next: from_mut(&mut list).cast(),
            ..Default::default()
        };

        // SAFETY: count query; output chain lives through both calls.
        unsafe {
            (self.instance.functions.formats)(self.physical, format, &mut props);
        }

        let mut items = vec![
            DrmFormatModifierPropertiesEXT::default();
            list.drm_format_modifier_count as usize
        ];
        list.p_drm_format_modifier_properties = items.as_mut_ptr();
        props.p_next = from_mut(&mut list).cast();

        // SAFETY: list points to count entries. Driver writes at most that many.
        unsafe {
            (self.instance.functions.formats)(self.physical, format, &mut props);
        }

        items.truncate(list.drm_format_modifier_count as usize);

        items
    }

    /// Transfer-source modifiers supported by the external host copier.
    pub fn copy_modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        if !self.copy_supported {
            return Ok(Vec::new());
        }

        let mut modifiers = self.modifiers(format)?;

        for modifier in &mut modifiers {
            let features = self.features(format.raw(), modifier.value, USAGE_TRANSFER_SRC)?;
            modifier.importable = features & MEMORY_FEATURE_IMPORTABLE != 0;
        }

        modifiers.retain(|modifier| modifier.importable && (1..=4).contains(&modifier.planes));

        Ok(modifiers)
    }

    /// Modifiers for `format` with sampled-import and color-attachment-export support.
    pub fn modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        let format = format.raw();
        self.modifier_properties(format)
            .iter()
            .map(|properties| {
                let value = properties.drm_format_modifier;
                let sampled = self.features(format, value, USAGE_SAMPLED)?;
                let attachment = self.features(format, value, USAGE_COLOR_ATTACHMENT)?;
                Ok(Modifier {
                    value,
                    planes: properties.drm_format_modifier_plane_count,
                    importable: sampled & MEMORY_FEATURE_IMPORTABLE != 0,
                    exportable: attachment & MEMORY_FEATURE_EXPORTABLE != 0,
                })
            })
            .collect()
    }

    /// `VkExternalMemoryFeatureFlags` for dma-buf images with `modifier` and `usage`.
    pub(super) fn features(&self, format: u32, modifier: u64, usage: u32) -> Result<u32> {
        Ok(self.image_support(format, modifier, usage)?.0)
    }

    /// External memory features and maximum extent of a 2D dma-buf image with
    /// `modifier` and `usage`. Unsupported combinations report no features.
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
            handle_type: MEMORY_HANDLE_DMA_BUF,
            ..Default::default()
        };

        let info = PhysicalDeviceImageFormatInfo2 {
            p_next: from_ref(&ext).cast(),
            format,
            image_type: VK_IMAGE_TYPE_2D,
            tiling: VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT,
            usage,
            ..Default::default()
        };

        let mut external = ExternalImageFormatProperties::default();
        let mut props = ImageFormatProperties2 {
            p_next: from_mut(&mut external).cast(),
            ..Default::default()
        };

        // SAFETY: valid single-plane color format, 2D image query, live input and output chains.
        let result = unsafe { (self.instance.functions.image)(self.physical, &info, &mut props) };

        if result == VK_ERROR_FORMAT_NOT_SUPPORTED {
            return Ok((0, Extent3D::default()));
        }

        super::check(result, "vkGetPhysicalDeviceImageFormatProperties2")?;
        Ok((
            external.external_memory_properties.external_memory_features,
            props.image_format_properties.max_extent,
        ))
    }
}
