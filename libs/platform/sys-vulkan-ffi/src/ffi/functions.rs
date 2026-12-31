//! Vulkan entry-point tables, loaded through `vkGet*ProcAddr`.

use super::*;
use std::ffi::{CStr, c_char, c_void};
use std::io::{Error, Result};

/// `PFN_vkVoidFunction`: an entry point before it is cast to its prototype.
type Proc = unsafe extern "system" fn();

/// `PFN_vkGetInstanceProcAddr` or `PFN_vkGetDeviceProcAddr`.
pub type GetProc = unsafe extern "system" fn(Handle, *const c_char) -> Option<Proc>;

/// `const VkAllocationCallbacks*`; callers always pass null.
type Alloc = *const c_void;

/// Untyped `const void*` argument, or a pointer to a struct callers never pass (always null).
type ConstVoid = *const c_void;

/// Resolves one entry point, failing with `missing` when the driver lacks it.
/// # Safety
///
/// As [`GetProc`]: `handle` is null or live and belongs to `get`'s implementation.
unsafe fn lookup(get: GetProc, handle: Handle, name: &CStr, missing: &'static str) -> Result<Proc> {
    // SAFETY: upheld by the caller; `name` is a NUL-terminated string that
    // outlives the call.
    let address = unsafe { get(handle, name.as_ptr()) };
    address.ok_or_else(|| Error::other(missing))
}

/// Declares a table of Vulkan function pointers and its `load` constructor.
///
/// Each entry names a field, the Vulkan command and its C prototype. `load`
/// resolves every command through the given `GetProc` and fails with
/// `missing <command>` on the first one the driver lacks.
///
/// Example input:
///
/// ```text
/// dispatch!(InstanceDestroy {
///     destroy: "vkDestroyInstance"(Handle, Alloc) -> (),
/// });
/// ```
///
/// Expansion:
///
/// ```text
/// pub struct InstanceDestroy {
///     pub destroy: unsafe extern "system" fn(Handle, Alloc) -> (),
/// }
///
/// impl InstanceDestroy {
///     pub unsafe fn load(get: GetProc, handle: Handle) -> Result<Self> {
///         Ok(Self {
///             destroy: {
///                 let name = CStr::from_bytes_with_nul(
///                     concat!("vkDestroyInstance", "\0").as_bytes(),
///                 )
///                 .unwrap();
///                 let address = lookup(get, handle, name, "missing vkDestroyInstance")?;
///                 unsafe {
///                     std::mem::transmute::<Proc, unsafe extern "system" fn(Handle, Alloc) -> ()>(
///                         address,
///                     )
///                 }
///             },
///         })
///     }
/// }
/// ```
macro_rules! dispatch {
    (
        $table:ident {
            $($field:ident: $name:literal ($($arg:ty),*) -> $ret:ty),* $(,)?
        }
    ) => {
        pub struct $table {
            $(pub $field: unsafe extern "system" fn($($arg),*) -> $ret,)*
        }

        impl $table {
            /// # Safety
            ///
            /// `get` must be a `vkGet*ProcAddr` of the Vulkan implementation that created
            /// `handle`, and `handle` must be null or live, as `get` requires.
            pub unsafe fn load(get: GetProc, handle: Handle) -> Result<Self> {
                Ok(Self {
                    $(
                        $field: {
                            let name = CStr::from_bytes_with_nul(
                                concat!($name, "\0").as_bytes(),
                            )
                            .expect("one NUL, at the end");
                            // SAFETY: upheld by the caller.
                            let address = unsafe { lookup(get, handle, name, concat!("missing ", $name)) }?;

                            // SAFETY: the declared argument and return types match the
                            // Vulkan C prototype of `$name`, so the cast pointer has the
                            // right ABI and signature.
                            unsafe {
                                std::mem::transmute::<
                                    Proc,
                                    unsafe extern "system" fn($($arg),*) -> $ret,
                                >(address)
                            }
                        },
                    )*
                })
            }
        }
    };
}

dispatch!(TimestampFns {
    create: "vkCreateQueryPool"(Handle, *const QueryPoolInfo, Alloc, *mut Handle) -> i32,
    destroy: "vkDestroyQueryPool"(Handle, Handle, Alloc) -> (),
    reset: "vkCmdResetQueryPool"(Handle, Handle, u32, u32) -> (),
    stamp: "vkCmdWriteTimestamp"(Handle, u32, Handle, u32) -> (),
    read: "vkGetQueryPoolResults"(Handle, Handle, u32, u32, usize, *mut c_void, u64, u32) -> i32,
});

dispatch!(TimeDomainFns {
    get: "vkGetPhysicalDeviceCalibrateableTimeDomainsEXT"(Handle, *mut u32, *mut u32) -> i32,
});

dispatch!(CalibrationFns {
    get: "vkGetCalibratedTimestampsEXT"(
        Handle, u32, *const CalibrationInfo, *mut u64, *mut u64
    ) -> i32,
});

dispatch!(Global {
    create: "vkCreateInstance"(*const InstanceCreateInfo, Alloc, *mut Handle) -> i32,
});

dispatch!(TimelineFns {
    signal: "vkSignalSemaphore"(Handle, *const SemaphoreSignalInfo) -> i32,
});

dispatch!(InstanceDestroy {
    destroy: "vkDestroyInstance"(Handle, Alloc) -> (),
});

dispatch!(InstanceFns {
    external_buffer: "vkGetPhysicalDeviceExternalBufferProperties"(
        Handle, *const PhysicalDeviceExternalBufferInfo, *mut ExternalBufferProperties
    ) -> (),
    memory: "vkGetPhysicalDeviceMemoryProperties"(
        Handle, *mut PhysicalDeviceMemoryProperties
    ) -> (),
    memory2: "vkGetPhysicalDeviceMemoryProperties2"(
        Handle, *mut PhysicalDeviceMemoryProperties2
    ) -> (),
    destroy: "vkDestroyInstance"(Handle, Alloc) -> (),
    enumerate: "vkEnumeratePhysicalDevices"(Handle, *mut u32, *mut Handle) -> i32,
    extensions: "vkEnumerateDeviceExtensionProperties"(
        Handle, *const c_char, *mut u32, *mut ExtensionProperties
    ) -> i32,
    properties: "vkGetPhysicalDeviceProperties2"(Handle, *mut PhysicalDeviceProperties2) -> (),
    families: "vkGetPhysicalDeviceQueueFamilyProperties"(
        Handle, *mut u32, *mut QueueFamilyProperties
    ) -> (),
    external_sem: "vkGetPhysicalDeviceExternalSemaphoreProperties"(
        Handle, *const PhysicalDeviceExternalSemaphoreInfo, *mut ExternalSemaphoreProperties
    ) -> (),
    features: "vkGetPhysicalDeviceFeatures2"(Handle, *mut PhysicalDeviceFeatures2) -> (),
    formats: "vkGetPhysicalDeviceFormatProperties2"(Handle, u32, *mut FormatProperties2) -> (),
    image: "vkGetPhysicalDeviceImageFormatProperties2"(
        Handle, *const PhysicalDeviceImageFormatInfo2, *mut ImageFormatProperties2
    ) -> i32,
    create: "vkCreateDevice"(Handle, *const DeviceCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_device: "vkDestroyDevice"(Handle, Alloc) -> (),
    device_proc: "vkGetDeviceProcAddr"(Handle, *const c_char) -> Option<Proc>,
});

dispatch!(DeviceFns {
    queue: "vkGetDeviceQueue"(Handle, u32, u32, *mut Handle) -> (),
    pool: "vkCreateCommandPool"(
        Handle, *const CommandPoolCreateInfo, Alloc, *mut Handle
    ) -> i32,
    drop_pool: "vkDestroyCommandPool"(Handle, Handle, Alloc) -> (),
    allocate: "vkAllocateCommandBuffers"(
        Handle, *const CommandBufferAllocateInfo, *mut Handle
    ) -> i32,
    begin: "vkBeginCommandBuffer"(Handle, *const CommandBufferBeginInfo) -> i32,
    end: "vkEndCommandBuffer"(Handle) -> i32,
    fence: "vkCreateFence"(Handle, *const FenceCreateInfo, Alloc, *mut Handle) -> i32,
    drop_fence: "vkDestroyFence"(Handle, Handle, Alloc) -> (),
    status: "vkGetFenceStatus"(Handle, Handle) -> i32,
    reset: "vkResetFences"(Handle, u32, *const Handle) -> i32,
    semaphore: "vkCreateSemaphore"(
        Handle, *const SemaphoreCreateInfo, Alloc, *mut Handle
    ) -> i32,
    drop_semaphore: "vkDestroySemaphore"(Handle, Handle, Alloc) -> (),
    export: "vkGetSemaphoreFdKHR"(Handle, *const SemaphoreGetFdInfoKHR, *mut i32) -> i32,
    submit: "vkQueueSubmit"(Handle, u32, *const SubmitInfo, Handle) -> i32,
    idle: "vkDeviceWaitIdle"(Handle) -> i32,
});

dispatch!(CopyFns {
    image: "vkCreateImage"(Handle, *const ImageCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_image: "vkDestroyImage"(Handle, Handle, Alloc) -> (),
    buffer: "vkCreateBuffer"(Handle, *const BufferCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_buffer: "vkDestroyBuffer"(Handle, Handle, Alloc) -> (),
    image_req: "vkGetImageMemoryRequirements"(Handle, Handle, *mut MemoryRequirements) -> (),
    buffer_req: "vkGetBufferMemoryRequirements"(Handle, Handle, *mut MemoryRequirements) -> (),
    fd_props: "vkGetMemoryFdPropertiesKHR"(Handle, u32, i32, *mut MemoryFdPropertiesKHR) -> i32,
    alloc: "vkAllocateMemory"(Handle, *const MemoryAllocateInfo, Alloc, *mut Handle) -> i32,
    free: "vkFreeMemory"(Handle, Handle, Alloc) -> (),
    bind_image: "vkBindImageMemory"(Handle, Handle, Handle, u64) -> i32,
    bind_images: "vkBindImageMemory2"(Handle, u32, *const BindImageMemoryInfo) -> i32,
    plane_req: "vkGetImageMemoryRequirements2"(
        Handle, *const ImageMemoryRequirementsInfo2, *mut MemoryRequirements2
    ) -> (),
    bind_buffer: "vkBindBufferMemory"(Handle, Handle, Handle, u64) -> i32,
    host_props: "vkGetMemoryHostPointerPropertiesEXT"(
        Handle, u32, Handle, *mut MemoryHostPointerPropertiesEXT
    ) -> i32,
    barrier: "vkCmdPipelineBarrier"(
        Handle, u32, u32, u32,
        u32, *const MemoryBarrier,
        u32, ConstVoid,
        u32, *const ImageMemoryBarrier
    ) -> (),
    copy: "vkCmdCopyImageToBuffer"(
        Handle, Handle, u32, Handle, u32, *const BufferImageCopy
    ) -> (),
    import: "vkImportSemaphoreFdKHR"(Handle, *const ImportSemaphoreFdInfoKHR) -> i32,
    wait: "vkWaitForFences"(Handle, u32, *const Handle, u32, u64) -> i32,
    free_cmd: "vkFreeCommandBuffers"(Handle, Handle, u32, *const Handle) -> (),
});

dispatch!(ProducerFns {
    upload: "vkCmdCopyBufferToImage"(
        Handle, Handle, Handle, u32, u32, *const BufferImageCopy
    ) -> (),
    memory_fd: "vkGetMemoryFdKHR"(Handle, *const MemoryGetFdInfoKHR, *mut i32) -> i32,
    layout: "vkGetImageSubresourceLayout"(
        Handle, Handle, *const ImageSubresource, *mut SubresourceLayout
    ) -> (),
    clear: "vkCmdClearColorImage"(
        Handle, Handle, u32, *const [f32; 4], u32, *const ImageSubresourceRange
    ) -> (),
});

mod graphics;
dispatch!(ModifierFns {
    image_modifier: "vkGetImageDrmFormatModifierPropertiesEXT"(
        Handle, Handle, *mut ImageDrmFormatModifierPropertiesEXT
    ) -> i32,
});
pub use graphics::GraphicsFns;

dispatch!(HostPixelFns {
    host_props: "vkGetMemoryHostPointerPropertiesEXT"(
        Handle, u32, Handle, *mut MemoryHostPointerPropertiesEXT
    ) -> i32,
});

dispatch!(FdImportFns {
    fd_props: "vkGetMemoryFdPropertiesKHR"(Handle, u32, i32, *mut MemoryFdPropertiesKHR) -> i32,
});
