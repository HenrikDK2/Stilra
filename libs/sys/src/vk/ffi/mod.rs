//! Raw Vulkan structs and entry points for x86_64.
//!
//! Struct names drop the `Vk` prefix of vulkan_core.h; field names are the
//! C names in snake case. Field offsets, size and alignment come from
//! vulkan_core.h and are checked at compile time.

/// Dispatchable or non-dispatchable Vulkan object handle (`VkInstance`, `VkImage`, ...).
pub(super) type Handle = *mut std::ffi::c_void;

/// Declares a `#[repr(C)]` Vulkan struct with compile-time layout checks.
///
/// Size and alignment follow the struct name; each field lists its byte
/// offset. All fields start zeroed in `Default`. The optional `#[s_type(..)]`
/// attribute sets the `s_type` field to the given `VkStructureType` value.
///
/// Example input:
///
/// ```text
/// layout! {
///     #[s_type(VK_STRUCTURE_TYPE_FENCE_CREATE_INFO)]
///     struct FenceCreateInfo(size 24, align 8) {
///         s_type: u32 = 0,
///         p_next: *const std::ffi::c_void = 8,
///         flags: u32 = 16,
///     }
/// }
/// ```
///
/// Expansion:
///
/// ```text
/// #[repr(C)]
/// #[derive(Clone, Copy)]
/// pub(in crate::vk) struct FenceCreateInfo {
///     pub(in crate::vk) s_type: u32,
///     pub(in crate::vk) p_next: *const std::ffi::c_void,
///     pub(in crate::vk) flags: u32,
/// }
///
/// impl Default for FenceCreateInfo {
///     fn default() -> Self {
///         let value: Self = unsafe { std::mem::zeroed() };
///         let value = Self { s_type: VK_STRUCTURE_TYPE_FENCE_CREATE_INFO, ..value };
///         value
///     }
/// }
///
/// const _: () = {
///     assert!(size_of::<FenceCreateInfo>() == 24 && align_of::<FenceCreateInfo>() == 8);
///     assert!(std::mem::offset_of!(FenceCreateInfo, s_type) == 0);
///     assert!(std::mem::offset_of!(FenceCreateInfo, p_next) == 8);
///     assert!(std::mem::offset_of!(FenceCreateInfo, flags) == 16);
/// };
/// ```
macro_rules! layout {
    (
        $(#[s_type($structure_type:ident)])?
        struct $name:ident(size $size:literal, align $align:literal) {
            $($field:ident: $field_type:ty = $offset:literal,)*
        }
    ) => {
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub(in crate::vk) struct $name {
            $(pub(in crate::vk) $field: $field_type,)*
        }

        impl Default for $name {
            fn default() -> Self {
                // SAFETY: every field is an integer, float, raw pointer, `Handle`,
                // another `layout!` struct or an array of these. All accept the
                // all-zero bit pattern (zero, 0.0 or null).
                let value: Self = unsafe { std::mem::zeroed() };
                $(
                    let value = Self { s_type: $structure_type, ..value };
                )?
                value
            }
        }

        const _: () = {
            assert!(size_of::<$name>() == $size && align_of::<$name>() == $align);
            $(
                assert!(std::mem::offset_of!($name, $field) == $offset);
            )*
        };
    };
}

mod structure_type;

mod command;
mod descriptor;
mod external;
mod format;
mod functions;
mod host;
mod instance;
mod pass;
mod pipeline;
mod ycbcr;

pub(super) use command::*;
pub(super) use descriptor::*;
pub(super) use external::*;
pub(super) use format::*;
pub(super) use functions::*;
pub(super) use host::*;
pub(super) use instance::*;
pub(super) use pass::*;
pub(super) use pipeline::*;
pub(super) use ycbcr::*;
