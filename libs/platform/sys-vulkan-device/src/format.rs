use super::Device;
use super::constants::{
    VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_FORMAT_B8G8R8A8_UNORM,
    VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT, VK_IMAGE_TYPE_2D,
};
use super::ffi::*;
use std::io::Result;
use std::ptr::{from_mut, from_ref};

const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;

/// `VK_FORMAT_A2B10G10R10_UNORM_PACK32`, layout of DRM `XBGR2101010` / `ABGR2101010`.
const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;

/// `VK_FORMAT_R16G16B16A16_SFLOAT`, layout of DRM `XBGR16161616F` / `ABGR16161616F`.
const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;

/// `VK_FORMAT_G8B8G8R8_422_UNORM`, memory layout of DRM `YUYV`.
const VK_FORMAT_G8B8G8R8_422_UNORM: u32 = 1000156000;

/// `VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM`, memory layout of DRM `YUV420` (`YU12`).
const VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM: u32 = 1000156002;

/// `VK_FORMAT_G8_B8R8_2PLANE_420_UNORM`, memory layout of DRM `NV12`.
const VK_FORMAT_G8_B8R8_2PLANE_420_UNORM: u32 = 1000156003;

/// `VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16`, memory layout of DRM `P010`.
const VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16: u32 = 1000156013;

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

/// `VK_ERROR_FORMAT_NOT_SUPPORTED`.
const VK_ERROR_FORMAT_NOT_SUPPORTED: i32 = -11;

/// DRM fourcc formats the renderer handles; names follow `drm_fourcc.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    XR24,
    AR24,
    XB24,
    AB24,
    XR30,
    AR30,
    XB30,
    AB30,
    /// Half-float RGB, 8 bytes per pixel, alpha ignored: DRM `XBGR16161616F`.
    /// Sampled in place only; no CPU reader exists for it.
    XB4H,
    /// Half-float RGBA, 8 bytes per pixel: DRM `ABGR16161616F`.
    AB4H,
    /// Y'CbCr 4:2:0: a luma plane and an interleaved CbCr plane, 8 bits.
    NV12,
    /// Like `NV12` with 16-bit samples holding 10 bits in the high bits.
    P010,
    /// Y'CbCr 4:2:2 in one plane, packed as Y0 Cb Y1 Cr.
    YUYV,
    /// Y'CbCr 4:2:0 in three planes: Y, Cb, Cr.
    YU12,
    /// Internal upload format for sampled RGBA32F color tables.
    Rgba32Float,
}

/// Geometry of one format plane: bytes per stored sample and the subsampling
/// divisors of its width and height.
pub struct PlaneShape {
    pub bytes: u32,
    pub x_div: u32,
    pub y_div: u32,
}

impl PlaneShape {
    const fn new(bytes: u32, x_div: u32, y_div: u32) -> Self {
        Self {
            bytes,
            x_div,
            y_div,
        }
    }

    /// Bytes of one tightly packed row of a `width` pixel image.
    pub fn row_bytes(&self, width: u32) -> u64 {
        u64::from(width / self.x_div) * u64::from(self.bytes)
    }

    /// Rows of a `height` pixel image.
    pub fn rows(&self, height: u32) -> u32 {
        height / self.y_div
    }
}

const PACKED: [PlaneShape; 1] = [PlaneShape::new(4, 1, 1)];
const HALF_FLOAT: [PlaneShape; 1] = [PlaneShape::new(8, 1, 1)];
const RGBA_FLOAT: [PlaneShape; 1] = [PlaneShape::new(16, 1, 1)];
const NV12: [PlaneShape; 2] = [PlaneShape::new(1, 1, 1), PlaneShape::new(2, 2, 2)];
const P010: [PlaneShape; 2] = [PlaneShape::new(2, 1, 1), PlaneShape::new(4, 2, 2)];
const YUYV: [PlaneShape; 1] = [PlaneShape::new(2, 1, 1)];
const YU12: [PlaneShape; 3] = [
    PlaneShape::new(1, 1, 1),
    PlaneShape::new(1, 2, 2),
    PlaneShape::new(1, 2, 2),
];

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
    pub fn raw(self) -> u32 {
        match self {
            Format::XR24 | Format::AR24 => VK_FORMAT_B8G8R8A8_UNORM,
            Format::XB24 | Format::AB24 => VK_FORMAT_R8G8B8A8_UNORM,
            Format::XR30 | Format::AR30 => VK_FORMAT_A2R10G10B10_UNORM_PACK32,
            Format::XB30 | Format::AB30 => VK_FORMAT_A2B10G10R10_UNORM_PACK32,
            Format::XB4H | Format::AB4H => VK_FORMAT_R16G16B16A16_SFLOAT,
            Format::NV12 => VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
            Format::P010 => VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16,
            Format::YUYV => VK_FORMAT_G8B8G8R8_422_UNORM,
            Format::YU12 => VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM,
            Format::Rgba32Float => 109, // VK_FORMAT_R32G32B32A32_SFLOAT
        }
    }

    /// The format with DRM fourcc `code`, if the renderer handles it.
    pub fn from_fourcc(code: [u8; 4]) -> Option<Self> {
        Some(match &code {
            b"XR24" => Format::XR24,
            b"AR24" => Format::AR24,
            b"XB24" => Format::XB24,
            b"AB24" => Format::AB24,
            b"XR30" => Format::XR30,
            b"AR30" => Format::AR30,
            b"XB30" => Format::XB30,
            b"AB30" => Format::AB30,
            b"XB4H" => Format::XB4H,
            b"AB4H" => Format::AB4H,
            b"NV12" => Format::NV12,
            b"P010" => Format::P010,
            b"YUYV" => Format::YUYV,
            b"YU12" => Format::YU12,
            _ => return None,
        })
    }

    /// Half-float RGB, whose pixels the host cannot read in four bytes.
    pub fn is_half_float(self) -> bool {
        matches!(self, Format::XB4H | Format::AB4H)
    }

    /// Y'CbCr formats, sampled through a conversion or copied plane by plane.
    pub fn is_ycbcr(self) -> bool {
        self.planes().len() > 1 || matches!(self, Format::YUYV)
    }

    /// Plane geometry; host copies store the planes tightly packed, in order.
    pub fn planes(self) -> &'static [PlaneShape] {
        match self {
            Self::XR24
            | Self::AR24
            | Self::XB24
            | Self::AB24
            | Self::XR30
            | Self::AR30
            | Self::XB30
            | Self::AB30 => &PACKED,
            Format::XB4H | Format::AB4H => &HALF_FLOAT,
            Format::NV12 => &NV12,
            Format::P010 => &P010,
            Format::YUYV => &YUYV,
            Format::YU12 => &YU12,
            Format::Rgba32Float => &RGBA_FLOAT,
        }
    }
}

impl Device {
    /// Whether an image of `format` and `modifier` can be sampled between texels.
    pub fn filters_linear(&self, format: Format, modifier: u64) -> bool {
        // VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT.
        const FILTER_LINEAR: u32 = 0x1000;

        // SAFETY: `Format::raw` is a `VkFormat`.
        unsafe { self.modifier_properties(format.raw()) }
            .iter()
            .any(|properties| {
                properties.drm_format_modifier == modifier
                    && properties.drm_format_modifier_tiling_features & FILTER_LINEAR != 0
            })
    }

    /// All DRM format modifiers the driver reports for `format`.
    ///
    /// # Safety
    ///
    /// `format` and the other raw values must be valid Vulkan enum and flag values.
    pub unsafe fn modifier_properties(&self, format: u32) -> Vec<DrmFormatModifierPropertiesEXT> {
        // SAFETY: upheld by the caller.
        unsafe { self.with_modifier_properties(format, <[_]>::to_vec) }
    }

    /// `read` over the DRM format modifiers of `format`, via the two-call
    /// `VkDrmFormatModifierPropertiesListEXT` query. Lists of up to `INLINE_MODIFIERS`, which
    /// each dma-buf copy asks for, stay on the stack.
    ///
    /// # Safety
    ///
    /// `format` and the other raw values must be valid Vulkan enum and flag values.
    pub unsafe fn with_modifier_properties<T>(
        &self,
        format: u32,
        read: impl FnOnce(&[DrmFormatModifierPropertiesEXT]) -> T,
    ) -> T {
        const INLINE_MODIFIERS: usize = 128;

        if self.modifier_fns.is_none() {
            return read(&[]);
        }

        let mut list = DrmFormatModifierPropertiesListEXT::default();
        let mut props = FormatProperties2 {
            p_next: from_mut(&mut list).cast(),
            ..Default::default()
        };

        // SAFETY: count query; output chain lives through both calls.
        unsafe {
            (self.instance.functions().formats)(self.physical, format, &mut props);
        }

        let count = list.drm_format_modifier_count as usize;
        let mut inline = [DrmFormatModifierPropertiesEXT::default(); INLINE_MODIFIERS];
        let mut spill = Vec::new();
        let items: &mut [DrmFormatModifierPropertiesEXT] = if count <= INLINE_MODIFIERS {
            &mut inline[..count]
        } else {
            spill.resize(count, DrmFormatModifierPropertiesEXT::default());
            &mut spill
        };
        list.p_drm_format_modifier_properties = items.as_mut_ptr();
        props.p_next = from_mut(&mut list).cast();

        // SAFETY: list points to count entries. Driver writes at most that many.
        unsafe {
            (self.instance.functions().formats)(self.physical, format, &mut props);
        }

        read(&items[..count.min(list.drm_format_modifier_count as usize)])
    }

    /// Transfer-source modifiers supported by the external host copier.
    pub fn copy_modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        if !self.copy_supported {
            return Ok(Vec::new());
        }

        let mut modifiers = self.modifiers(format)?;

        for modifier in &mut modifiers {
            // SAFETY: a `VkFormat` and a constant usage.
            let features =
                unsafe { self.features(format.raw(), modifier.value, USAGE_TRANSFER_SRC) }?;
            modifier.importable = features & MEMORY_FEATURE_IMPORTABLE != 0;
        }

        modifiers.retain(|modifier| modifier.importable && (1..=4).contains(&modifier.planes));

        Ok(modifiers)
    }

    /// Modifiers for `format` with sampled-import and color-attachment-export support.
    pub fn modifiers(&self, format: Format) -> Result<Vec<Modifier>> {
        let format = format.raw();
        // SAFETY: `Format::raw` is a `VkFormat`.
        unsafe { self.modifier_properties(format) }
            .iter()
            .map(|properties| {
                let value = properties.drm_format_modifier;
                // SAFETY: a `VkFormat` and constant usages.
                let (sampled, attachment) = unsafe {
                    (
                        self.features(format, value, USAGE_SAMPLED)?,
                        self.features(format, value, USAGE_COLOR_ATTACHMENT)?,
                    )
                };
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
    ///
    /// # Safety
    ///
    /// `format` and the other raw values must be valid Vulkan enum and flag values.
    pub unsafe fn features(&self, format: u32, modifier: u64, usage: u32) -> Result<u32> {
        // SAFETY: upheld by the caller.
        Ok(unsafe { self.image_support(format, modifier, usage) }?.0)
    }

    /// External memory features and maximum extent of a 2D dma-buf image with
    /// `modifier` and `usage`. Unsupported combinations report no features.
    ///
    /// # Safety
    ///
    /// `format` and the other raw values must be valid Vulkan enum and flag values.
    pub unsafe fn image_support(
        &self,
        format: u32,
        modifier: u64,
        usage: u32,
    ) -> Result<(u32, Extent3D)> {
        // SAFETY: upheld by the caller.
        unsafe { self.image_support_with(format, modifier, usage, 0) }
    }

    /// Like `image_support`, for images created with `flags` (`VkImageCreateFlags`).
    ///
    /// # Safety
    ///
    /// `format` and the other raw values must be valid Vulkan enum and flag values.
    pub unsafe fn image_support_with(
        &self,
        format: u32,
        modifier: u64,
        usage: u32,
        flags: u32,
    ) -> Result<(u32, Extent3D)> {
        if self.modifier_fns.is_none() {
            return Ok((0, Extent3D::default()));
        }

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
            flags,
            ..Default::default()
        };

        let mut external = ExternalImageFormatProperties::default();
        let mut props = ImageFormatProperties2 {
            p_next: from_mut(&mut external).cast(),
            ..Default::default()
        };

        // SAFETY: valid format, 2D image query, live input and output chains.
        let result = unsafe { (self.instance.functions().image)(self.physical, &info, &mut props) };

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
