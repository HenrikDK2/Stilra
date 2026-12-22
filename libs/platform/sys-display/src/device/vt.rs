//! Foreground Linux text console. SIGUSR1 is blocked and consumed by the event loop.
use std::{
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::MetadataExt,
    },
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use stilra_sys::syscall::{io_none, ioctl};

// linux/vt.h console requests.
const VT_GETMODE: usize = 0x5601;
const VT_SETMODE: usize = 0x5602;
const VT_GETSTATE: usize = 0x5603;
const VT_RELDISP: usize = 0x5605;
const VT_ACTIVATE: usize = 0x5606;

// linux/kd.h console requests.
const KDGETLED: usize = 0x4b31;
const KDGKBLED: usize = 0x4b64;
const KDSKBLED: usize = 0x4b65;
const LED_NUM: u8 = 2;
const LED_CAPS: u8 = 4;

const KDSETMODE: usize = 0x4b3a;
const KDGETMODE: usize = 0x4b3b;
const KDGKBMODE: usize = 0x4b44;
const KDSKBMODE: usize = 0x4b45;

/// `DRM_IOCTL_DROP_MASTER = _IO('d', 0x1f)` from drm/drm.h.
const DRM_IOCTL_DROP_MASTER: usize = io_none(b'd', 0x1f);
const _: () = assert!(DRM_IOCTL_DROP_MASTER == 0x641f);

// linux/vt.h `vt_mode.mode` values.
const VT_AUTO: u8 = 0;
const VT_PROCESS: u8 = 1;

/// `VT_RELDISP` argument that allows a pending release.
const VT_RELEASE_ALLOWED: i32 = 1;
/// `VT_ACKACQ`: `VT_RELDISP` argument that acknowledges an acquire.
const VT_ACKACQ: i32 = 2;

// linux/kd.h display and keyboard modes.
const KD_TEXT: i32 = 0;
const KD_GRAPHICS: i32 = 1;
const K_OFF: i32 = 4;

// asm-generic/signal.h signals the kernel sends for VT release and acquire.
const SIGUSR1: i16 = 10;
const SIGUSR2: i16 = 12;

/// `makedev(TTY_MAJOR, 0)`: device number of virtual console 0. Console
/// `n` has device number `TTY_DEVICE_BASE + n`.
const TTY_DEVICE_BASE: u64 = 0x400;
/// Device numbers of `/dev/tty1` through `/dev/tty63` (`MAX_NR_CONSOLES`).
const VIRTUAL_CONSOLES: std::ops::RangeInclusive<u64> = 0x401..=0x43f;

const STDIN: &str = "/proc/self/fd/0";

unsafe extern "C" {
    fn tcgetpgrp(fd: i32) -> i32;
    fn getpid() -> i32;
    fn getpgrp() -> i32;
}

/// linux/vt.h `struct vt_mode`.
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Mode {
    mode: u8,
    wait: u8,
    release: i16,
    acquire: i16,
    free: i16,
}

/// linux/vt.h `struct vt_stat`.
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct VtState {
    /// Number of the console currently shown.
    active: u16,
    signal: u16,
    state: u16,
}

/// Run console read request `request`, which fills one `T`.
fn read_value<T: Default>(file: &File, request: usize) -> io::Result<T> {
    let mut value = T::default();

    // SAFETY: private callers pair each read request with writable storage
    // of the UAPI type the kernel fills.
    crate::retry_eintr(|| unsafe { ioctl(file.as_raw_fd(), request, &mut value) })?;

    Ok(value)
}

/// Refusal text of `Console::check`; `tty-check` relays it unchanged.
const NOT_TEXT_VT: &str = "stdin must be the active foreground text VT in KD_TEXT";

/// Accepts the `KDGETMODE` value of a console that is not yet taken over.
fn text_display(display: i32) -> io::Result<()> {
    if display == KD_TEXT {
        Ok(())
    } else {
        Err(io::Error::other(NOT_TEXT_VT))
    }
}

/// Whether the calling process group owns the terminal of `file`.
fn in_foreground_group(file: &File) -> bool {
    // SAFETY: tcgetpgrp takes a live descriptor and getpgrp no arguments.
    unsafe { tcgetpgrp(file.as_raw_fd()) == getpgrp() }
}

/// Console state saved on entry and restored on exit, panic, fault or
/// termination signal.
///
/// Lives in a process-wide `OnceLock`, so `restore` only touches immutable
/// data and is callable from signal handlers.
struct Saved {
    /// The text console the compositor took over.
    file: File,
    /// DRM card whose master is dropped on restore.
    card: crate::drm::Card,
    /// Process that saved the state. Forked children must not restore.
    pid: i32,
    mode: Mode,
    keyboard: i32,
    display: i32,
}

impl Saved {
    /// Run a console request that takes an integer argument by value.
    fn set_scalar(&self, request: usize, value: i32) -> io::Result<()> {
        // SAFETY: callers pass console requests that take a scalar argument.
        crate::retry_eintr(|| unsafe { ioctl(self.file.as_raw_fd(), request, value) }).map(drop)
    }

    fn set_mode(&self, mode: &Mode) -> io::Result<()> {
        // SAFETY: VT_SETMODE copies one struct vt_mode from the live `mode`.
        crate::retry_eintr(|| unsafe { ioctl(self.file.as_raw_fd(), VT_SETMODE, mode) }).map(drop)
    }

    /// Restore keyboard, display and VT modes and drop DRM master.
    /// Async-signal-safe: no allocation, locks or logging, errors ignored.
    fn restore(&self) {
        let console = self.file.as_raw_fd();

        // SAFETY: getpid takes no arguments. The descriptors and saved mode
        // live for the rest of the process. KDSKBMODE and KDSETMODE take
        // scalars, VT_SETMODE reads one vt_mode and DROP_MASTER ignores its
        // argument.
        unsafe {
            if getpid() != self.pid {
                return;
            }

            let _ = crate::retry_eintr(|| ioctl(console, KDSKBMODE, self.keyboard));
            let _ = crate::retry_eintr(|| ioctl(console, KDSETMODE, self.display));
            let _ = crate::retry_eintr(|| ioctl(console, VT_SETMODE, &self.mode));
            let _ = crate::retry_eintr(|| {
                ioctl(self.card.as_fd().as_raw_fd(), DRM_IOCTL_DROP_MASTER, 0)
            });
        }
    }
}

static SAVED: OnceLock<Saved> = OnceLock::new();

/// Set once the console has been modified and must be restored.
static ARMED: AtomicBool = AtomicBool::new(false);

mod managed;
pub use managed::ManagedConsole;

pub(crate) fn emergency_restore() {
    managed::restore();

    if ARMED.load(Ordering::Acquire)
        && let Some(saved) = SAVED.get()
    {
        saved.restore();
    }
}

/// The text console in graphics mode with process-controlled VT switching.
/// Dropping it restores the saved console state.
pub struct Console(&'static Saved);

impl Console {
    /// Open stdin and require it to be the active text VT, owned by our
    /// process group.
    fn foreground() -> io::Result<File> {
        let file = OpenOptions::new().read(true).write(true).open(STDIN)?;
        let device = file.metadata()?.rdev();
        let state: VtState = read_value(&file, VT_GETSTATE)?;

        // Short-circuit order keeps tcgetpgrp for real consoles only.
        if !VIRTUAL_CONSOLES.contains(&device)
            || device - TTY_DEVICE_BASE != u64::from(state.active)
            || !in_foreground_group(&file)
        {
            return Err(io::Error::other(
                "start wm in the foreground on an active text VT",
            ));
        }

        Ok(file)
    }

    /// Dry-run preflight: stdin is the active foreground text VT, still in `KD_TEXT`.
    pub fn check() -> io::Result<()> {
        Self::foreground()
            .and_then(|file| read_value(&file, KDGETMODE))
            .and_then(text_display)
            .map_err(|_| io::Error::other(NOT_TEXT_VT))
    }

    /// Take over the console: save its state, install restore hooks, then
    /// switch to process-controlled VT, keyboard off and graphics mode.
    pub fn enter(card: &crate::drm::Card) -> io::Result<Self> {
        let file = Self::foreground()?;
        let saved = Saved {
            card: card.clone(),
            // SAFETY: getpid takes no arguments.
            pid: unsafe { getpid() },
            mode: read_value(&file, VT_GETMODE)?,
            keyboard: read_value(&file, KDGKBMODE)?,
            display: read_value(&file, KDGETMODE)?,
            file,
        };

        if saved.mode.mode != VT_AUTO || saved.display != KD_TEXT {
            return Err(io::Error::other("VT is already owned"));
        }

        SAVED
            .set(saved)
            .map_err(|_| io::Error::other("console already initialized"))?;
        let console = Self(SAVED.get().expect("set above"));

        stilra_sys::event::install_fault_handlers(emergency_restore)?;
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            emergency_restore();
            previous(info);
        }));
        ARMED.store(true, Ordering::Release);

        if stilra_sys::event::terminating() {
            return Err(io::Error::other("shutdown during console entry"));
        }

        console.0.set_mode(&Mode {
            mode: VT_PROCESS,
            release: SIGUSR1,
            acquire: SIGUSR2,
            ..Default::default()
        })?;
        console.0.set_scalar(KDSKBMODE, K_OFF)?;
        console.0.set_scalar(KDSETMODE, KD_GRAPHICS)?;

        if stilra_sys::event::terminating() {
            return Err(io::Error::other("shutdown during console entry"));
        }

        Ok(console)
    }

    /// Num Lock indicator on the active virtual console.
    pub fn num_lock_led(&self) -> io::Result<bool> {
        self.lock_led(LED_NUM)
    }

    /// Caps Lock indicator on the active virtual console.
    pub fn caps_lock_led(&self) -> io::Result<bool> {
        self.lock_led(LED_CAPS)
    }

    fn lock_led(&self, mask: u8) -> io::Result<bool> {
        let leds: u8 = read_value(&self.0.file, KDGETLED)?;
        Ok(leds & mask != 0)
    }

    /// Request a Num Lock change while preserving other keyboard LED flags.
    pub fn set_num_lock(&self, enabled: bool) -> io::Result<bool> {
        let flags: u8 = read_value(&self.0.file, KDGKBLED)?;
        let flags = (flags & !LED_NUM) | (u8::from(enabled) * LED_NUM);

        self.0.set_scalar(KDSKBLED, i32::from(flags))?;

        let current: u8 = read_value(&self.0.file, KDGKBLED)?;

        Ok(current & LED_NUM != 0)
    }

    /// Whether our console is the one currently shown.
    pub fn active(&self) -> io::Result<bool> {
        let state: VtState = read_value(&self.0.file, VT_GETSTATE)?;
        Ok(self.0.file.metadata()?.rdev() == TTY_DEVICE_BASE + u64::from(state.active))
    }

    /// Ask the kernel to show console `n`.
    pub fn switch(&self, n: u16) -> io::Result<()> {
        self.0.set_scalar(VT_ACTIVATE, n.into())
    }

    /// Allow a pending switch away from our console.
    pub fn release(&self) -> io::Result<()> {
        self.0.set_scalar(VT_RELDISP, VT_RELEASE_ALLOWED)
    }

    /// Acknowledge a switch back to our console.
    pub fn acquire(&self) -> io::Result<()> {
        self.0.set_scalar(VT_RELDISP, VT_ACKACQ)
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.0.restore();
        ARMED.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_mode_passes_the_preflight() {
        assert!(text_display(KD_TEXT).is_ok());
        assert!(text_display(KD_GRAPHICS).is_err());
    }

    #[test]
    fn preflight_refuses_with_the_tty_check_message_off_console() {
        if let Err(error) = Console::check() {
            assert_eq!(error.to_string(), NOT_TEXT_VT);
        }
    }
}
