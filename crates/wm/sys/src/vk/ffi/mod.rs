//! Field offsets, size and alignment from x86_64 vulkan_core.h.
pub(super) type Handle = *mut std::ffi::c_void;
macro_rules! layout {
    ($name:ident, $size:literal, $align:literal $(, tag $tag:literal)?; $($field:ident: $ty:ty = $offset:literal,)*) => {
        #[repr(C)]
        #[derive(Clone, Copy)]
        pub(in crate::vk) struct $name { $(pub(in crate::vk) $field: $ty,)* }
        impl Default for $name {
            fn default() -> Self {
                // SAFETY: all fields are integers, floats, raw pointers or arrays of these.
                let value: Self = unsafe { std::mem::zeroed() };
                $(let value = Self { s_type: $tag, ..value };)?
                value
            }
        }
        const _: () = {
            assert!(size_of::<$name>() == $size && align_of::<$name>() == $align);
            $(assert!(std::mem::offset_of!($name, $field) == $offset);)*
        };
    };
}

mod command;
mod external;
mod host;
pub(super) use external::*;
pub(super) use host::*;
mod format;
mod functions;
pub(super) use functions::*;
mod instance;
pub(super) use command::*;
pub(super) use format::*;
pub(super) use instance::*;
mod descriptor;
mod pass;
mod pipeline;
pub(super) use descriptor::*;
pub(super) use pass::*;
pub(super) use pipeline::*;
