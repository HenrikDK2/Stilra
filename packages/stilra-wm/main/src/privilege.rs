//! `CAP_SYS_NICE` of the session compositor, for its HIGH-priority Vulkan queue.
//!
//! `stilra-session` execs NixOS's `/run/wrappers/bin/stilra-wm` (nix/modules/nixos.nix),
//! which passes the capability on in the ambient set. [`startup`] keeps it in permitted
//! only, for the session compositor with `vk-global-priority`, and only when no variable
//! can steer what the Vulkan loader, Mesa or the linker load
//! ([`privileged_env_blocker`](stilra_sys_vulkan::vk::privileged_env_blocker)) and the
//! process is single-threaded; otherwise it drops it at once and later logs
//! `dropped: environment` or `dropped: threads`. [`open_and_drop`] opens the device with it, then drops it from
//! every thread before config, companions, clients, D-Bus or rtkit. Until then the
//! device-creation thread and threads it creates (Mesa's) hold it. The bounding set stays
//! unchanged. While held, Mesa sees no user paths (`privilege::user_paths`) and the
//! device opens without the Vulkan loader. The greeter compositor and the display keeper never keep it.
//!
//! Dumps: while held, the process is non-dumpable, so no same-user process can trace or
//! read it. Once dropped it holds no more than any user process, and the session
//! compositor becomes dumpable again for profilers and core capture; the greeter stays
//! non-dumpable (`dumps`).

use crate::{dumps, gpu};
use std::io;
use std::sync::OnceLock;
use stilra_sys::privilege::{self, NICE_BIT, Nice, TaskCaps};

/// This thread's sets as exec left them, before [`startup`] changed anything.
static START: OnceLock<Option<TaskCaps>> = OnceLock::new();

/// Restricts the capabilities while single-threaded; `allowed` is false for helper modes.
pub(crate) fn startup(allowed: bool) -> io::Result<()> {
    START.get_or_init(own_caps);
    // opt-switch: owner=lead since=2026-12-17
    let wanted = allowed && !dumps::is_greeter() && stilra_sys::opt!("vk-global-priority");
    // Checked before anything loads: the loader reads these when the device opens.
    let blocker = wanted
        .then(|| stilra_sys_vulkan::vk::privileged_env_blocker(std::env::vars_os()))
        .flatten();
    let nice = privilege::startup(wanted && blocker.is_none())?;

    if nice == Nice::Held {
        stilra_sys::secret::disable_dumps()?;
    }

    // Logging starts later; `open_and_drop` reports why it was dropped at startup.
    let reason = match (nice, blocker) {
        (Nice::Dropped, Some(variable)) => Some(Early::Environment(variable)),
        // Wanted and held, yet dropped: startup found a second thread.
        (Nice::Dropped, None) if wanted => Some(Early::Threads),
        _ => None,
    };
    EARLY.get_or_init(|| reason);

    Ok(())
}

/// Why [`startup`] dropped a capability the compositor wanted.
enum Early {
    /// This variable could steer what the graphics stack loads.
    Environment(String),
    /// Another thread already existed.
    Threads,
}

static EARLY: OnceLock<Option<Early>> = OnceLock::new();

/// Opens the renderer's device while `CAP_SYS_NICE` is held, then drops it everywhere.
/// A failed drop is an error: the compositor must not run on with it.
pub(crate) fn open_and_drop(renderer: gpu::Selection, backend: &str) -> io::Result<()> {
    let start = START.get().copied().flatten();
    let no_new_privs = privilege::no_new_privs()?;
    stilra_log::info!(
        "privilege",
        cap_prm = hex(start.map(|caps| caps.permitted)),
        cap_eff = hex(start.map(|caps| caps.effective)),
        cap_inh = hex(start.map(|caps| caps.inheritable)),
        cap_amb = hex(start.map(|caps| caps.ambient)),
        no_new_privs = no_new_privs,
        "capabilities at start"
    );

    match privilege::nice() {
        Nice::Missing => {
            stilra_log::info!("privilege", state = "missing", "CAP_SYS_NICE missing");

            if no_new_privs && !dumps::is_greeter() {
                stilra_log::warn!(
                    "privilege",
                    "NoNewPrivileges is set: the stilra-wm wrapper's capability is ignored"
                );
            }
        }
        Nice::Held => {
            // Mesa must not read `~/.drirc` or the user's shader cache while held.
            let hidden = privilege::user_paths::hide();
            let early = renderer.open_early::<stilra_sys_vulkan::vk::Canvas>(backend);
            let dropped = privilege::drop_nice();
            hidden.restore();
            let dropped = dropped?;
            stilra_log::info!(
                "privilege",
                state = "dropped",
                global_priority = early.map_or("none", |outcome| outcome.as_str()),
                signalled = dropped.signalled,
                bounding = "unchanged",
                "CAP_SYS_NICE dropped"
            );
        }
        Nice::Dropped => match EARLY.get().and_then(Option::as_ref) {
            Some(Early::Environment(variable)) => stilra_log::info!(
                "privilege",
                state = "dropped",
                reason = "environment",
                variable = variable,
                "dropped: environment"
            ),
            Some(Early::Threads) => stilra_log::warn!(
                "privilege",
                state = "dropped",
                reason = "threads",
                "dropped: threads"
            ),
            None => stilra_log::info!("privilege", state = "dropped", "CAP_SYS_NICE dropped"),
        },
    }

    verify()?;

    if privilege::nice() == Nice::Dropped && !dumps::is_greeter() {
        privilege::restore_dumps()?;
    }

    Ok(())
}

/// Fails unless no thread holds `CAP_SYS_NICE` outside its bounding set; logs the union,
/// bounding set included (unchanged: as full as any user process's).
fn verify() -> io::Result<()> {
    let tasks = privilege::tasks()?;
    let union = |field: fn(&TaskCaps) -> u64| tasks.iter().fold(0, |all, caps| all | field(caps));
    let (prm, eff) = (union(|c| c.permitted), union(|c| c.effective));
    let (inh, amb) = (union(|c| c.inheritable), union(|c| c.ambient));
    stilra_log::info!(
        "privilege",
        tasks = tasks.len(),
        cap_prm = hex(Some(prm)),
        cap_eff = hex(Some(eff)),
        cap_inh = hex(Some(inh)),
        cap_amb = hex(Some(amb)),
        cap_bnd = hex(Some(union(|c| c.bounding))),
        "capabilities after drop"
    );

    if (prm | eff | inh | amb) & NICE_BIT != 0 {
        return Err(io::Error::other("a thread still holds CAP_SYS_NICE"));
    }

    Ok(())
}

fn own_caps() -> Option<TaskCaps> {
    let tid = stilra_sys::scheduling::thread_id();
    privilege::tasks()
        .ok()?
        .into_iter()
        .find(|caps| caps.tid as u64 == tid)
}

fn hex(value: Option<u64>) -> String {
    value.map_or_else(|| "unknown".into(), |value| format!("{value:#x}"))
}
