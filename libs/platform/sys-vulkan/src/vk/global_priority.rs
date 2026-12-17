//! Optional HIGH queue priority (`VK_KHR_global_priority` / `VK_EXT_global_priority`).
//!
//! Under client load the compositor's GPU jobs wait in the gfx queue behind client work;
//! a HIGH queue is scheduled ahead of it. amdgpu needs `CAP_SYS_NICE` for HIGH on a render
//! node and otherwise fails device creation with `VK_ERROR_NOT_PERMITTED_KHR`.
use super::ffi::DeviceQueueGlobalPriorityCreateInfo;
use std::ffi::CStr;

/// `VK_QUEUE_GLOBAL_PRIORITY_HIGH_KHR`.
const PRIORITY_HIGH: u32 = 512;

/// What happened to the global-priority request, logged once at device open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The `vk-global-priority` switch is off.
    Off,
    /// The device lacks the extension.
    Unsupported,
    /// Device creation succeeded with a HIGH queue.
    Granted,
    /// Device creation failed with the request (`VkResult` code, usually
    /// `VK_ERROR_NOT_PERMITTED_KHR`); the device was created with the default priority.
    Denied(i32),
}

impl Outcome {
    /// Short name for logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Unsupported => "unsupported",
            Self::Granted => "granted",
            Self::Denied(_) => "denied",
        }
    }

    /// Numeric tag for profiler captures: 0 off, 1 unsupported, 2 granted, 3 denied.
    pub fn tag(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Unsupported => 1,
            Self::Granted => 2,
            Self::Denied(_) => 3,
        }
    }
}

/// Why no HIGH priority is requested, or `None` to request it.
pub(super) fn skipped(extension: Option<&CStr>) -> Option<Outcome> {
    if extension.is_none() {
        return Some(Outcome::Unsupported);
    }

    // opt-switch: owner=lead since=2026-12-17
    if !stilra_sys::opt!("vk-global-priority") {
        return Some(Outcome::Off);
    }

    stilra_sys::opt_active!("vk-global-priority");
    None
}

/// Creates the device through `attempt`, first with a HIGH global priority chained to the
/// queue unless `skipped` says why not, then without it if that failed.
/// `attempt` receives the chain to attach to the queue create info, if any.
pub(super) fn create(
    skipped: Option<Outcome>,
    mut attempt: impl FnMut(Option<&DeviceQueueGlobalPriorityCreateInfo>) -> i32,
) -> (i32, Outcome) {
    if let Some(outcome) = skipped {
        return (attempt(None), outcome);
    }

    let high = DeviceQueueGlobalPriorityCreateInfo {
        global_priority: PRIORITY_HIGH,
        ..Default::default()
    };
    let result = attempt(Some(&high));

    if result == 0 {
        return (result, Outcome::Granted);
    }

    (attempt(None), Outcome::Denied(result))
}

#[cfg(test)]
mod tests;
