//! Optional elevated queue priority (`VK_KHR_global_priority` / `VK_EXT_global_priority`).
//!
//! Under client load the compositor's GPU jobs wait in the gfx queue behind client work;
//! a REALTIME or HIGH queue is scheduled ahead of it. amdgpu needs `CAP_SYS_NICE` on a
//! render node and otherwise fails device creation with `VK_ERROR_NOT_PERMITTED_KHR`.
//! The request is made only while the process holds it (`stilra_sys::privilege`), raised
//! into effective for `vkCreateDevice`; without it, or once dropped, the device keeps the
//! default.
use super::ffi::DeviceQueueGlobalPriorityCreateInfo;
use std::ffi::CStr;
use stilra_sys::privilege::Nice;

/// `VK_QUEUE_GLOBAL_PRIORITY_HIGH_KHR`.
const PRIORITY_HIGH: u32 = 512;

/// `VK_QUEUE_GLOBAL_PRIORITY_REALTIME_KHR`.
const PRIORITY_REALTIME: u32 = 1024;

pub use stilra_sys_vulkan_api::vk::GlobalPriority as Outcome;

/// Why no elevated priority is requested, or `None` to request it.
pub(super) fn skipped(extension: Option<&CStr>) -> Option<Outcome> {
    // opt-switch: owner=lead since=2026-12-17
    let switch = extension.is_some() && stilra_sys::opt!("vk-global-priority");
    let skipped = decide(extension.is_some(), switch, stilra_sys::privilege::nice());

    if skipped.is_none() {
        stilra_sys::opt_active!("vk-global-priority");
    }

    skipped
}

/// [`skipped`] from the extension, the switch and the capability state.
fn decide(extension: bool, switch: bool, nice: Nice) -> Option<Outcome> {
    match (extension, switch, nice) {
        (false, _, _) => Some(Outcome::Unsupported),
        (_, false, _) => Some(Outcome::Off),
        (_, _, Nice::Missing) => Some(Outcome::Missing),
        (_, _, Nice::Dropped) => Some(Outcome::Dropped),
        (_, _, Nice::Held) => None,
    }
}

/// Creates the device through `attempt`, probing REALTIME then HIGH global priority
/// chained to the queue unless `skipped` says why not, then falling back to default.
/// `attempt` receives the chain to attach to the queue create info, if any.
pub(super) fn create(
    skipped: Option<Outcome>,
    mut attempt: impl FnMut(Option<&DeviceQueueGlobalPriorityCreateInfo>) -> i32,
) -> (i32, Outcome) {
    if let Some(outcome) = skipped {
        return (attempt(None), outcome);
    }

    // CAP_SYS_NICE is effective only for these device-creation attempts: the calling
    // thread and threads Mesa creates hold it until the drop before any client starts.
    let result = stilra_sys::privilege::with_nice(|| {
        let mut last = 0;
        for global_priority in [PRIORITY_REALTIME, PRIORITY_HIGH] {
            let info = DeviceQueueGlobalPriorityCreateInfo {
                global_priority,
                ..Default::default()
            };
            last = attempt(Some(&info));
            if last == 0 {
                return Ok(());
            }
        }
        Err(last)
    });

    match result {
        Ok(()) => (0, Outcome::Granted),
        Err(code) => (attempt(None), Outcome::Denied(code)),
    }
}

#[cfg(test)]
mod tests;
