use super::*;

#[test]
fn dump_protection_precedes_input_and_covers_authentication() {
    use std::{env, process::Command};
    use stilra_sys::secret::dumps_disabled;

    // Dumpability applies to the whole process. Isolate this check from
    // other tests and make both display and authentication unavailable.
    if env::var("WAYLAND_DISPLAY").as_deref() != Ok("/dev/null") {
        let status = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("XDG_DATA_DIRS", "/dev/null")
            .env("WAYLAND_DISPLAY", "/dev/null")
            .arg("dump_protection_precedes_input_and_covers_authentication")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    assert!(crate::app::run().is_err());
    assert!(dumps_disabled().unwrap());
    std::thread::spawn(|| {
        let mut password = Credential::field(32);
        password.insert('x');
        assert!(dumps_disabled().unwrap());
        assert!(matches!(
            run_helper(None, "fixture", password),
            Verdict::Unavailable(_)
        ));
        assert!(dumps_disabled().unwrap());
    })
    .join()
    .unwrap();
}
