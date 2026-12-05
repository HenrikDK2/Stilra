//! Structs for Y'CbCr sampler conversions and disjoint multi-planar memory
//! (core Vulkan 1.1).
use super::*;

/// `VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_CREATE_INFO`.
const SAMPLER_YCBCR_CONVERSION_CREATE_INFO: u32 = 1000156000;

/// `VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO`.
const SAMPLER_YCBCR_CONVERSION_INFO: u32 = 1000156001;

/// `VK_STRUCTURE_TYPE_BIND_IMAGE_PLANE_MEMORY_INFO`.
const BIND_IMAGE_PLANE_MEMORY_INFO: u32 = 1000156002;

/// `VK_STRUCTURE_TYPE_IMAGE_PLANE_MEMORY_REQUIREMENTS_INFO`.
const IMAGE_PLANE_MEMORY_REQUIREMENTS_INFO: u32 = 1000156003;

/// `VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES`.
const PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES: u32 = 1000156004;

/// `VK_STRUCTURE_TYPE_BIND_IMAGE_MEMORY_INFO`.
const BIND_IMAGE_MEMORY_INFO: u32 = 1000157001;

/// `VK_STRUCTURE_TYPE_IMAGE_MEMORY_REQUIREMENTS_INFO_2`.
const IMAGE_MEMORY_REQUIREMENTS_INFO_2: u32 = 1000146001;

/// `VK_STRUCTURE_TYPE_MEMORY_REQUIREMENTS_2`.
const MEMORY_REQUIREMENTS_2: u32 = 1000146003;

/// `VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FEATURES_2`.
const PHYSICAL_DEVICE_FEATURES_2: u32 = 1000059000;

layout! {
    #[s_type(SAMPLER_YCBCR_CONVERSION_CREATE_INFO)]
    struct SamplerYcbcrConversionCreateInfo(size 64, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        format: u32 = 16,
        ycbcr_model: u32 = 20,
        ycbcr_range: u32 = 24,
        components: ComponentMapping = 28,
        x_chroma_offset: u32 = 44,
        y_chroma_offset: u32 = 48,
        chroma_filter: u32 = 52,
        force_explicit_reconstruction: u32 = 56,
    }
}

layout! {
    #[s_type(SAMPLER_YCBCR_CONVERSION_INFO)]
    struct SamplerYcbcrConversionInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        conversion: Handle = 16,
    }
}

layout! {
    #[s_type(BIND_IMAGE_PLANE_MEMORY_INFO)]
    struct BindImagePlaneMemoryInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        plane_aspect: u32 = 16,
    }
}

layout! {
    #[s_type(IMAGE_PLANE_MEMORY_REQUIREMENTS_INFO)]
    struct ImagePlaneMemoryRequirementsInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        plane_aspect: u32 = 16,
    }
}

layout! {
    #[s_type(PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES)]
    struct PhysicalDeviceSamplerYcbcrConversionFeatures(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        sampler_ycbcr_conversion: u32 = 16,
    }
}

layout! {
    #[s_type(BIND_IMAGE_MEMORY_INFO)]
    struct BindImageMemoryInfo(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        image: Handle = 16,
        memory: Handle = 24,
        memory_offset: u64 = 32,
    }
}

layout! {
    #[s_type(IMAGE_MEMORY_REQUIREMENTS_INFO_2)]
    struct ImageMemoryRequirementsInfo2(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        image: Handle = 16,
    }
}

layout! {
    #[s_type(MEMORY_REQUIREMENTS_2)]
    struct MemoryRequirements2(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        memory_requirements: MemoryRequirements = 16,
    }
}

layout! {
    #[s_type(PHYSICAL_DEVICE_FEATURES_2)]
    struct PhysicalDeviceFeatures2(size 240, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        features: [u32; 55] = 16,
    }
}
