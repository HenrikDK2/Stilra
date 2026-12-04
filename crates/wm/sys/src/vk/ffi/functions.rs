use super::*;
use std::ffi::{CStr, c_char, c_void};
use std::io::{Error, Result};
type Proc = unsafe extern "system" fn();
pub(in crate::vk) type GetProc = unsafe extern "system" fn(Handle, *const c_char) -> Option<Proc>;
type Alloc = *const c_void;
macro_rules! dispatch {
    ($table:ident { $($field:ident: $name:literal ($($arg:ty),*) -> $ret:ty),* $(,)? }) => {
        pub(in crate::vk) struct $table {
            $(pub $field: unsafe extern "system" fn($($arg),*) -> $ret,)*
        }
        impl $table {
            pub fn load(get: GetProc, handle: Handle) -> Result<Self> {
                Ok(Self { $($field: {
                    let name = CStr::from_bytes_with_nul(concat!($name,"\0").as_bytes()).unwrap();
                    // SAFETY: handle belongs to this dispatch scope; name lives through lookup.
                    let addr = unsafe { get(handle, name.as_ptr()) }.ok_or_else(|| Error::other(concat!("missing ",$name)))?;
                    // SAFETY: each function declaration below matches its Vulkan C prototype.
                    unsafe { std::mem::transmute::<Proc,unsafe extern "system" fn($($arg),*) -> $ret>(addr) }
                },)* })
            }
        }
    };
}
dispatch!(Global {
    create: "vkCreateInstance"(*const InstanceCreateInfo, Alloc, *mut Handle) -> i32
});
dispatch!(InstanceDestroy {destroy: "vkDestroyInstance"(Handle, Alloc) -> ()});
dispatch!(InstanceFns {
    destroy: "vkDestroyInstance"(Handle, Alloc) -> (),
    enumerate: "vkEnumeratePhysicalDevices"(Handle,*mut u32,*mut Handle) -> i32,
    extensions: "vkEnumerateDeviceExtensionProperties"(Handle,*const c_char,*mut u32,*mut ExtensionProperties) -> i32,
    properties: "vkGetPhysicalDeviceProperties2"(Handle,*mut PhysicalDeviceProperties2) -> (),
    families: "vkGetPhysicalDeviceQueueFamilyProperties"(Handle,*mut u32,*mut QueueFamilyProperties) -> (),
    external_sem: "vkGetPhysicalDeviceExternalSemaphoreProperties"(Handle,*const PhysicalDeviceExternalSemaphoreInfo,*mut ExternalSemaphoreProperties) -> (),
    formats: "vkGetPhysicalDeviceFormatProperties2"(Handle,u32,*mut FormatProperties2) -> (),
    image: "vkGetPhysicalDeviceImageFormatProperties2"(Handle,*const PhysicalDeviceImageFormatInfo2,*mut ImageFormatProperties2) -> i32,
    create: "vkCreateDevice"(Handle,*const DeviceCreateInfo,Alloc,*mut Handle) -> i32,
    destroy_device: "vkDestroyDevice"(Handle,Alloc) -> (),
    device_proc: "vkGetDeviceProcAddr"(Handle,*const c_char) -> Option<Proc>
});
dispatch!(DeviceFns {
    queue: "vkGetDeviceQueue"(Handle,u32,u32,*mut Handle) -> (),
    pool: "vkCreateCommandPool"(Handle,*const CommandPoolCreateInfo,Alloc,*mut Handle) -> i32,
    drop_pool: "vkDestroyCommandPool"(Handle,Handle,Alloc) -> (),
    allocate: "vkAllocateCommandBuffers"(Handle,*const CommandBufferAllocateInfo,*mut Handle) -> i32,
    begin: "vkBeginCommandBuffer"(Handle,*const CommandBufferBeginInfo) -> i32,
    end: "vkEndCommandBuffer"(Handle) -> i32,
    fence: "vkCreateFence"(Handle,*const FenceCreateInfo,Alloc,*mut Handle) -> i32,
    drop_fence: "vkDestroyFence"(Handle,Handle,Alloc) -> (),
    status: "vkGetFenceStatus"(Handle,Handle) -> i32,
    reset: "vkResetFences"(Handle,u32,*const Handle) -> i32,
    semaphore: "vkCreateSemaphore"(Handle,*const SemaphoreCreateInfo,Alloc,*mut Handle) -> i32,
    drop_semaphore: "vkDestroySemaphore"(Handle,Handle,Alloc) -> (),
    export: "vkGetSemaphoreFdKHR"(Handle,*const SemaphoreGetFdInfoKHR,*mut i32) -> i32,
    submit: "vkQueueSubmit"(Handle,u32,*const SubmitInfo,Handle) -> i32,
    idle: "vkDeviceWaitIdle"(Handle) -> i32
});
