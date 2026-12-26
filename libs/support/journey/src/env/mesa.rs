//! Xwayland needs the dev shell's EGL vendor and GBM backend only in
//! the headless sandbox, where /run/opengl-driver is unavailable.

use std::{path::Path, process::Command};

pub(super) const EGL: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
pub(super) const GBM: &str = "GBM_BACKENDS_PATH";

pub(super) fn configure(command: &mut Command, marker: &Path, store: &Path, mesa: Option<&Path>) {
    let Some(mesa) = mesa else { return };
    // A pinned Nix output is a direct child of the store, never a traversal.
    if !marker.is_file() || mesa.parent() != Some(store) || mesa.file_name().is_none() {
        return;
    }

    let vendor = mesa.join("share/glvnd/egl_vendor.d/50_mesa.json");
    let backend = mesa.join("lib/gbm");
    if vendor.is_file() && backend.is_dir() {
        command.env(EGL, vendor).env(GBM, backend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsStr, fs};
    use stilra_test::Sandbox;

    fn value<'a>(command: &'a Command, name: &str) -> Option<&'a OsStr> {
        command.get_envs().find(|(key, _)| *key == name)?.1
    }

    #[test]
    fn only_a_complete_sandbox_driver_pair_replaces_host_settings() {
        let root = Sandbox::new("journey-mesa");
        let marker = root.join("headless-fixtures");
        let store = root.create_dir("store");
        let mesa = root.create_dir("store/pinned-mesa");
        let vendor = root
            .create_dir("store/pinned-mesa/share/glvnd/egl_vendor.d")
            .join("50_mesa.json");
        let backend = root.create_dir("store/pinned-mesa/lib/gbm");
        fs::write(&vendor, "{}").unwrap();

        let launch = |path: &Path| {
            let mut command = Command::new("case");
            command.env_clear();
            for key in [EGL, GBM] {
                if super::super::keep(&key.into()) {
                    command.env(key, "host");
                }
            }

            configure(&mut command, &marker, &store, Some(path));
            command
        };

        let unchanged = |path: &Path| {
            let command = launch(path);
            assert_eq!(value(&command, EGL), Some(OsStr::new("host")));
            assert_eq!(value(&command, GBM), Some(OsStr::new("host")));
        };

        unchanged(&mesa);
        fs::write(&marker, "").unwrap();
        let sandbox = launch(&mesa);
        assert_eq!(value(&sandbox, EGL), Some(vendor.as_os_str()));
        assert_eq!(value(&sandbox, GBM), Some(backend.as_os_str()));

        unchanged(&mesa.join("../pinned-mesa"));
        unchanged(&store.join("../store/pinned-mesa"));
        fs::remove_dir(&backend).unwrap();
        fs::write(&backend, "").unwrap();
        unchanged(&mesa);
        fs::remove_file(&backend).unwrap();
        fs::create_dir(&backend).unwrap();
        fs::remove_file(&vendor).unwrap();
        unchanged(&mesa);
    }
}
