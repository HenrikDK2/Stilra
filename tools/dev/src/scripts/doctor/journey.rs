//! Whether this host can run sandboxed journeys.

use super::{Doctor, exists_matching};
use crate::scripts::env_util::{find_in, var};
use std::path::{Path, PathBuf};

pub(super) fn checks(doctor: &mut Doctor) {
    let dir = |name: &str| var(name).is_some_and(|path| Path::new(&path).is_dir());
    let fonts = dir("JOURNEY_FONTS");
    doctor.report("Journey fonts", fonts);
    doctor.report("Sandbox store", Path::new("/nix/store").is_dir());
    let mesa = var("WM_APPS_MESA").map(|m| PathBuf::from(m).join("share/vulkan/icd.d"));
    let found = mesa.is_some_and(|icd| exists_matching(&icd, "lvp_icd", ".json"));
    doctor.report("Mesa Lavapipe manifest (WM_APPS_MESA)", found);
    // Match the launcher's namespaces without exposing the checkout or a writable home.
    let probe = find_in(&doctor.path(), "true").and_then(|p| resolve_dir(&p));
    let probe = probe.map(|p| p.display().to_string()).unwrap_or_default();
    let mounts: Vec<&str> = if probe.starts_with("/nix/store/") {
        vec!["--ro-bind", "/nix/store", "/nix/store"]
    } else {
        vec![
            "--ro-bind",
            "/usr",
            "/usr",
            "--ro-bind-try",
            "/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
        ]
    };
    let mut args = vec![
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
    ];
    args.extend(mounts);
    args.extend(["--", probe.as_str()]);
    let ok = doctor
        .command("bwrap", &args)
        .status()
        .is_ok_and(|status| status.success());
    doctor.report("Bubblewrap namespace launch", ok);
}

/// `program` with only its directory's links resolved. Nix links `true` to one `coreutils` binary
/// that picks its command by the name it was started with, so the file name must survive.
fn resolve_dir(program: &Path) -> Option<PathBuf> {
    let dir = std::fs::canonicalize(program.parent()?).ok()?;

    Some(dir.join(program.file_name()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;
    use std::os::unix::fs::symlink;

    #[test]
    fn resolving_a_program_keeps_its_name() {
        let dir = TempDir::new("doctor-probe");
        dir.write("store/coreutils", "");
        symlink("coreutils", dir.join("store/true")).unwrap();
        symlink("store", dir.join("profile")).unwrap();
        let store = std::fs::canonicalize(dir.join("store")).unwrap();

        assert_eq!(
            resolve_dir(&dir.join("profile/true")),
            Some(store.join("true"))
        );
    }
}
