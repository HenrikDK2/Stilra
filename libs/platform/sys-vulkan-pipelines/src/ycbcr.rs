//! Y'CbCr sampling: a sampler conversion per (format, conversion), its
//! immutable sampler, and the quad pipelines whose layout embeds it.
use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_SHADER_STAGE_FRAGMENT_BIT};
use super::{Format, QuadPipelines, check};
use crate::shaders;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// `VkSamplerYcbcrModelConversion` values.
const MODEL_709: u32 = 2;
const MODEL_601: u32 = 3;
const MODEL_2020: u32 = 4;

/// `VK_SAMPLER_YCBCR_RANGE_ITU_FULL` and `VK_SAMPLER_YCBCR_RANGE_ITU_NARROW`.
const RANGE_FULL: u32 = 0;
const RANGE_NARROW: u32 = 1;

/// `VK_CHROMA_LOCATION_COSITED_EVEN` and `VK_CHROMA_LOCATION_MIDPOINT`.
const LOCATION_COSITED_EVEN: u32 = 0;
const LOCATION_MIDPOINT: u32 = 1;

/// `VK_FILTER_NEAREST` and `VK_FILTER_LINEAR`.
const FILTER_NEAREST: u32 = 0;
const FILTER_LINEAR: u32 = 1;

/// `VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE`; conversions require it.
const ADDRESS_CLAMP_TO_EDGE: u32 = 2;

/// `VkFormatFeatureFlagBits` of Y'CbCr conversions.
const FEATURE_MIDPOINT_CHROMA: u32 = 0x0002_0000;
const FEATURE_LINEAR_CHROMA_FILTER: u32 = 0x0004_0000;
const FEATURE_COSITED_CHROMA: u32 = 0x0080_0000;

pub use stilra_sys_vulkan_api::vk::{ChromaSite, Ycbcr, YcbcrModel};

/// Graphics state that samples one Y'CbCr format with one conversion.
///
/// Every handle starts null and is filled in construction order, so `Drop`
/// releases a partially constructed value correctly.
pub struct YcbcrPipelines {
    pub(crate) graphics: Rc<QuadPipelines>,
    pub(crate) conversion: Handle,
    sampler: Handle,
    /// One combined image sampler with `sampler` immutable.
    pub(crate) set_layout: Handle,
    /// Like the quad layout, with `set_layout`.
    pub(crate) layout: Handle,
    /// BLIT and ROUNDED, the textured quad pipelines.
    pub(crate) blit: Handle,
    pub(crate) rounded: Handle,
    /// Lazy BLIT_HDR, ROUNDED_HDR, COLOR_HDR, COLOR_HDR opaque pipelines for hdr_scene_pass.
    pub(crate) hdr: [std::cell::Cell<Handle>; 4],
    pub(crate) bottom: Option<[f32; 2]>,
}

impl YcbcrPipelines {
    #[inline]
    pub fn conversion(&self) -> Handle {
        self.conversion
    }

    /// One combined image sampler with the immutable Y'CbCr sampler.
    #[inline]
    pub fn set_layout(&self) -> Handle {
        self.set_layout
    }

    /// Like the quad layout, with `set_layout`.
    #[inline]
    pub fn layout(&self) -> Handle {
        self.layout
    }

    #[inline]
    pub fn blit(&self) -> Handle {
        self.blit
    }

    #[inline]
    pub fn rounded(&self) -> Handle {
        self.rounded
    }

    #[inline]
    pub fn bottom(&self) -> Option<[f32; 2]> {
        self.bottom
    }

    /// Creates the conversion and pipelines for `format` with `modifier` tiling.
    /// Unsupported chroma sites fall back to the supported one; chroma is
    /// filtered linearly where the format allows it.
    pub fn new(
        graphics: Rc<QuadPipelines>,
        format: Format,
        modifier: u64,
        ycbcr: Ycbcr,
        bottom_sited: bool,
    ) -> Result<Self> {
        if !graphics.device.samples_ycbcr() || !format.is_ycbcr() {
            return Err(Error::other("Y'CbCr sampling unsupported"));
        }

        // SAFETY: `Format::raw` is a `VkFormat`.
        let properties = unsafe { graphics.device.modifier_properties(format.raw()) };
        let features = properties
            .iter()
            .find(|properties| properties.drm_format_modifier == modifier)
            .map_or(0, |properties| {
                properties.drm_format_modifier_tiling_features
            });

        let bottom = if bottom_sited && format != Format::YUYV {
            if features & FEATURE_LINEAR_CHROMA_FILTER == 0 {
                return Err(Error::other(
                    "bottom-sited chroma requires linear reconstruction",
                ));
            }

            Some(match ycbcr.model {
                YcbcrModel::Bt601 => [0.299, 0.114],
                YcbcrModel::Bt709 => [0.2126, 0.0722],
                YcbcrModel::Bt2020 => [0.2627, 0.0593],
            })
        } else {
            None
        };
        let mut state = Self {
            bottom,
            graphics,
            conversion: null_mut(),
            sampler: null_mut(),
            set_layout: null_mut(),
            layout: null_mut(),
            blit: null_mut(),
            rounded: null_mut(),
            hdr: [const { std::cell::Cell::new(null_mut()) }; 4],
        };

        state.create_conversion(format, ycbcr, features)?;
        state.create_layouts()?;
        state.create_pipelines()?;

        Ok(state)
    }

    fn create_conversion(&mut self, format: Format, ycbcr: Ycbcr, features: u32) -> Result<()> {
        let site = |site: ChromaSite| {
            let cosited = features & FEATURE_COSITED_CHROMA != 0;
            let midpoint = features & FEATURE_MIDPOINT_CHROMA != 0;

            match site {
                ChromaSite::CositedEven if cosited => Ok(LOCATION_COSITED_EVEN),
                ChromaSite::Midpoint if midpoint => Ok(LOCATION_MIDPOINT),
                _ if cosited => Ok(LOCATION_COSITED_EVEN),
                _ if midpoint => Ok(LOCATION_MIDPOINT),
                _ => Err(Error::other("no Y'CbCr chroma location supported")),
            }
        };

        let filter = if features & FEATURE_LINEAR_CHROMA_FILTER != 0 {
            FILTER_LINEAR
        } else {
            FILTER_NEAREST
        };

        let info = SamplerYcbcrConversionCreateInfo {
            format: format.raw(),
            // YCBCR_IDENTITY expands range and leaves Cr, Y and Cb independent.
            ycbcr_model: match ycbcr.model {
                _ if self.bottom.is_some() => 1,
                YcbcrModel::Bt601 => MODEL_601,
                YcbcrModel::Bt709 => MODEL_709,
                YcbcrModel::Bt2020 => MODEL_2020,
            },
            ycbcr_range: if ycbcr.full_range {
                RANGE_FULL
            } else {
                RANGE_NARROW
            },
            x_chroma_offset: site(ycbcr.x_site)?,
            y_chroma_offset: if self.bottom.is_some() {
                if features & FEATURE_COSITED_CHROMA == 0 {
                    return Err(Error::other(
                        "bottom-sited chroma requires cosited sampling",
                    ));
                }

                LOCATION_COSITED_EVEN
            } else {
                site(ycbcr.y_site)?
            },
            chroma_filter: filter,
            ..Default::default()
        };

        let device = self.graphics.device.device();
        let functions = &self.graphics.functions;

        // SAFETY: the feature is enabled, the format supports the chosen chroma
        // locations and filter, and identity components need nothing further.
        unsafe {
            check(
                (functions.create_conversion)(device, &info, null(), &mut self.conversion),
                "vkCreateSamplerYcbcrConversion",
            )?;
        }

        let conversion = SamplerYcbcrConversionInfo {
            conversion: self.conversion,
            ..Default::default()
        };

        // Sampler filters must match the chroma filter.
        let sampler = SamplerCreateInfo {
            p_next: std::ptr::from_ref(&conversion).cast(),
            mag_filter: filter,
            min_filter: filter,
            address_mode_u: ADDRESS_CLAMP_TO_EDGE,
            address_mode_v: ADDRESS_CLAMP_TO_EDGE,
            address_mode_w: ADDRESS_CLAMP_TO_EDGE,
            ..Default::default()
        };

        // SAFETY: the conversion is live; the chain lives through the call.
        unsafe {
            check(
                (functions.create_sampler)(device, &sampler, null(), &mut self.sampler),
                "vkCreateSampler",
            )
        }
    }

    /// Creates the set layout with the immutable sampler, and the pipeline layout.
    fn create_layouts(&mut self) -> Result<()> {
        let device = self.graphics.device.device();
        let functions = &self.graphics.functions;
        let binding = DescriptorSetLayoutBinding {
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 1,
            stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
            p_immutable_samplers: &self.sampler,
            ..Default::default()
        };

        let set = DescriptorSetLayoutCreateInfo {
            binding_count: 1,
            p_bindings: &binding,
            ..Default::default()
        };

        // SAFETY: one binding whose immutable sampler is live and owned here.
        unsafe {
            check(
                (functions.create_set_layout)(device, &set, null(), &mut self.set_layout),
                "vkCreateDescriptorSetLayout",
            )?;
        }

        self.layout = self.graphics.pipeline_layout(self.set_layout)?;

        Ok(())
    }

    fn create_pipelines(&mut self) -> Result<()> {
        let graphics = self.graphics.clone();
        // SAFETY: checked-in SPIR-V.
        let vertex = unsafe { graphics.module(shaders::QUAD) }?;
        let mut result = Ok(());

        for (code, slot) in [
            (shaders::BLIT, &mut self.blit),
            (shaders::ROUNDED, &mut self.rounded),
        ] {
            let code = if self.bottom.is_some() {
                shaders::BOTTOM
            } else {
                code
            };

            // SAFETY: checked-in SPIR-V.
            let fragment = match unsafe { graphics.module(code) } {
                Ok(fragment) => fragment,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            };

            // SAFETY: live modules and this value's layout, all of this device.
            let pipeline = unsafe { graphics.pipeline_with(vertex, fragment, self.layout) };

            // SAFETY: module creation succeeded; pipeline creation has returned.
            unsafe {
                (graphics.functions.destroy_shader)(graphics.device.device(), fragment, null())
            };

            match pipeline {
                Ok(pipeline) => *slot = pipeline,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }

        // SAFETY: `vertex` is a live module; every pipeline creation has returned.
        unsafe { (graphics.functions.destroy_shader)(graphics.device.device(), vertex, null()) };

        result
    }
}

impl Drop for YcbcrPipelines {
    fn drop(&mut self) {
        let device = self.graphics.device.device();
        let functions = &self.graphics.functions;

        // SAFETY: textures sampling through these pipelines hold an `Rc` of this
        // value until their frames complete. Destroy functions accept null.
        unsafe {
            (functions.destroy_pipeline)(device, self.blit, null());
            (functions.destroy_pipeline)(device, self.rounded, null());
            for pipeline in &self.hdr {
                (functions.destroy_pipeline)(device, pipeline.get(), null());
            }

            (functions.destroy_layout)(device, self.layout, null());
            (functions.destroy_set_layout)(device, self.set_layout, null());
            (functions.destroy_sampler)(device, self.sampler, null());
            (functions.destroy_conversion)(device, self.conversion, null());
        }
    }
}
