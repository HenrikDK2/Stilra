//! The greeter compositor handles every keystroke typed at the login screen. Each of its
//! process images turns non-dumpable before it reads config or opens a socket, seat or secret:
//! no core dump, and no ptrace or memory read by other processes of the greeter user. An exec
//! resets the flag, so [`protect`] runs first in `main`, which every image enters, the
//! Vulkan-layer re-exec of `wm_gpu::options::Selection::prepare` included.

use std::ffi::OsStr;

/// Whether the raw arguments ask for the greeter compositor. Read before option parsing, so
/// a malformed command line also errs on the protected side.
fn greeter<A: AsRef<OsStr>>(args: impl IntoIterator<Item = A>) -> bool {
    args.into_iter().any(|arg| arg.as_ref() == "--greeter")
}

/// Whether this process image is the greeter compositor.
pub(crate) fn is_greeter() -> bool {
    greeter(std::env::args_os().skip(1))
}

/// Makes this process image non-dumpable when it is the greeter compositor.
pub(crate) fn protect() -> std::io::Result<()> {
    if greeter(std::env::args_os().skip(1)) {
        stilra_sys::secret::disable_dumps()?;
    }

    Ok(())
}

/// Test probe for the image that serves: prints its dumpable state and stops the run.
#[cfg(feature = "testing")]
pub(crate) fn report() -> std::io::Result<bool> {
    if stilra_sys::test_var!("WM_TEST_REPORT_DUMPS").is_none() {
        return Ok(false);
    }

    println!("dumps-disabled={}", stilra_sys::secret::dumps_disabled()?);

    Ok(true)
}

#[cfg(feature = "unit-tests")]
mod tests {
    #[stilra_unit::test]
    fn only_the_greeter_flag_selects_protection() {
        assert!(super::greeter([
            "--backend",
            "kms",
            "--greeter",
            "/bin/greeter"
        ]));
        assert!(!super::greeter([
            "--backend",
            "kms",
            "--config",
            "/etc/greeter"
        ]));
        assert!(!super::greeter::<&str>([]));
    }
}
