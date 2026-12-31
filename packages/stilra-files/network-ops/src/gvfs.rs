mod gio;
mod smb;
pub use gio::parse_gio_mount_li;
pub use smb::smb_location;

use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GvfsDevice {
    pub name: String,
    pub uri: String,
    pub smb: Option<SmbLabel>,
    pub mount_point: Option<PathBuf>,
    pub mounted: bool,
    pub device_type: GvfsDeviceType,
}

/// Display fields from a mounted SMB share, independent of user info and URI encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SmbLabel {
    pub share: String,
    pub server: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GvfsDeviceType {
    Mtp,
    Afc,
    Gphoto2,
    Smb,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GvfsAction {
    Mount(String),
    Unmount(String),
    Eject(String),
}

pub fn discover() -> Vec<GvfsDevice> {
    discover_with(Path::new("gio"), runtime_gvfs_dir().as_deref())
}

fn discover_with(gio: &Path, gvfs_dir: Option<&Path>) -> Vec<GvfsDevice> {
    let _stall = stilra_log::StallGuard::start("files-gvfs", "discover", 500);
    let mut devices = Vec::new();
    let mut cmd = Command::new(gio);
    cmd.args(["mount", "-li"]);

    if let Ok((status, stdout)) = stilra_sys_proc::process_output::run_timeout(
        cmd,
        std::time::Duration::from_secs(3),
        || false,
        256 * 1024,
    ) && status.success()
    {
        devices.extend(parse_gio_mount_li(&String::from_utf8_lossy(&stdout)));
    }

    if let Some(dir) = gvfs_dir {
        merge_gvfs_dir(&mut devices, dir);
    }

    devices
}

pub fn mounted_devices(dir: &Path) -> Vec<GvfsDevice> {
    let mut devices = Vec::new();
    merge_gvfs_dir(&mut devices, dir);
    devices
}

fn merge_gvfs_dir(devices: &mut Vec<GvfsDevice>, dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        let (uri, label, dtype, smb) = if name.starts_with("smb-share:") {
            let Some(mount) = smb::from_dirname(name) else {
                continue;
            };

            (
                mount.uri,
                mount.name,
                GvfsDeviceType::Smb,
                Some(mount.label),
            )
        } else {
            let (uri, dtype) = uri_from_dirname(name);

            (uri, human_name(name, dtype), dtype, None)
        };
        let key = uri.trim_end_matches('/');
        // perf-ok: small bounded `devices`; linear scan beats building an index
        let existing = devices
            .iter()
            .position(|device| device.mount_point.as_ref() == Some(&path))
            .or_else(|| {
                // perf-ok: small bounded `devices`; linear scan beats building an index
                devices.iter().position(|device| {
                    device.mount_point.is_none() && device.uri.trim_end_matches('/') == key
                })
            });

        if let Some(index) = existing {
            let dev = &mut devices[index];
            dev.mount_point = Some(path);
            dev.smb = smb;

            if dtype == GvfsDeviceType::Smb && dev.device_type == GvfsDeviceType::Other {
                dev.name = label;
                dev.uri = uri;
                dev.device_type = dtype;
            }

            dev.mounted = true;
        } else {
            devices.push(GvfsDevice {
                name: label,
                smb,
                uri,
                mount_point: Some(path),
                mounted: true,
                device_type: dtype,
            });
        }
    }
}

pub fn perform(action: &GvfsAction) -> io::Result<String> {
    perform_with(Path::new("gio"), action)
}

fn perform_with(gio: &Path, action: &GvfsAction) -> io::Result<String> {
    let _stall = stilra_log::StallGuard::start("files-gvfs", "perform", 1000);
    let uri = match action {
        GvfsAction::Mount(uri) | GvfsAction::Unmount(uri) | GvfsAction::Eject(uri) => uri,
    };
    let is_smb = smb::is_uri(uri);

    if is_smb && !smb::safe_userinfo(uri) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Passwords cannot be included in an SMB address",
        ));
    }

    let mut cmd = Command::new(gio);
    cmd.arg("mount");

    match action {
        GvfsAction::Mount(uri) => {
            cmd.arg("--").arg(uri);
        }
        GvfsAction::Unmount(uri) => {
            cmd.arg("-u").arg("--").arg(uri);
        }
        GvfsAction::Eject(uri) => {
            cmd.arg("-u").arg("-e").arg("--").arg(uri);
        }
    }

    cmd.stdin(std::process::Stdio::null());
    let deadline = stilra_sys::time::instant() + std::time::Duration::from_secs(15);
    let (status, stdout, stderr) =
        stilra_sys_proc::process_output::read_until(cmd, deadline, |out| {
            use std::io::Read;
            let mut bytes = Vec::new();
            if let Err(err) = io::Read::take(&mut *out, 64 * 1024).read_to_end(&mut bytes) {
                stilra_log::debug!("files-gvfs", error = err, "failed reading gio mount output");
            }

            if let Err(err) = io::copy(out, &mut io::sink()) {
                stilra_log::debug!(
                    "files-gvfs",
                    error = err,
                    "failed draining gio mount output"
                );
            }
            Ok(bytes)
        })?;

    if status.success() {
        Ok(if is_smb {
            String::new()
        } else {
            String::from_utf8_lossy(&stdout).into_owned()
        })
    } else {
        let stderr = String::from_utf8_lossy(&stderr);

        Err(io::Error::other(if is_smb {
            smb::map_error(&stderr)
        } else {
            map_gio_error(&stderr)
        }))
    }
}

pub fn map_gio_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();

    if lower.contains("locked")
        || lower.contains("permission")
        || lower.contains("empty")
        || lower.contains("transport endpoint is not connected")
    {
        "Unlock phone and allow file transfer".into()
    } else if lower.contains("lockdown") || lower.contains("pairing") || lower.contains("trust") {
        "Tap Trust on iPhone".into()
    } else if stderr.trim().is_empty() {
        "Failed to mount device".into()
    } else {
        stderr.trim().into()
    }
}

pub fn read_space(path: &Path) -> Option<stilra_sys::fs::Space> {
    crate::statvfs::read(path).ok().filter(|s| s.total > 0)
}

fn runtime_gvfs_dir() -> Option<PathBuf> {
    runtime_gvfs_dir_with(stilra_os_api::xdg::runtime_dir().as_deref(), || {
        let uid = std::fs::metadata("/proc/self").ok()?.uid();

        Some(PathBuf::from(format!("/run/user/{uid}")))
    })
}

fn runtime_gvfs_dir_with(
    runtime: Option<&Path>,
    fallback: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    let existing_gvfs = |root: &Path| {
        let path = root.join("gvfs");

        (root.is_absolute() && path.is_dir()).then_some(path)
    };

    runtime
        .and_then(existing_gvfs)
        .or_else(|| fallback().as_deref().and_then(existing_gvfs))
}

fn uri_from_dirname(name: &str) -> (String, GvfsDeviceType) {
    let schemes = [
        ("mtp", GvfsDeviceType::Mtp),
        ("afc", GvfsDeviceType::Afc),
        ("gphoto2", GvfsDeviceType::Gphoto2),
    ];

    for (scheme, dtype) in schemes {
        if let Some(rest) = name.strip_prefix(&format!("{scheme}:")) {
            let host = rest.strip_prefix("host=").unwrap_or(rest);
            return (format!("{scheme}://{}/", decoded(host)), dtype);
        }
    }

    (format!("file:///{name}"), GvfsDeviceType::Other)
}

/// The plain text of a percent-encoded name; one that is not valid text stays as it is.
fn decoded(name: &str) -> String {
    stilra_file_uri::decode_field(name).unwrap_or_else(|| name.to_owned())
}

fn human_name(name: &str, dtype: GvfsDeviceType) -> String {
    match dtype {
        GvfsDeviceType::Mtp => "Android Phone".into(),
        GvfsDeviceType::Afc => "iPhone".into(),
        GvfsDeviceType::Gphoto2 => "Digital Camera".into(),
        GvfsDeviceType::Smb => "Network Share".into(),
        GvfsDeviceType::Other => decoded(name),
    }
}

#[cfg(test)]
mod smb_tests;
#[cfg(test)]
mod tests;
