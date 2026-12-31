//! Device capabilities cached for the memory reports and the dma-buf import path.

use super::ffi::{PhysicalDeviceMemoryProperties2 as MemoryProperties, *};
use std::ffi::CStr;

pub const BUDGET_EXTENSION: &CStr = c"VK_EXT_memory_budget";
pub type BudgetQuery = unsafe extern "system" fn(Handle, *mut MemoryProperties);

/// Cached dma-buf transfer-source capability check and `vkGetMemoryFdPropertiesKHR`.
pub type ShmImportCache =
    std::sync::OnceLock<std::result::Result<FdImportFns, (i32, &'static str)>>;
