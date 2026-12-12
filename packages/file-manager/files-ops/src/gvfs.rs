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
    pub mount_point: Option<PathBuf>,
    pub mounted: bool,
    pub device_type: GvfsDeviceType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GvfsDeviceType {
    Mtp,
    Afc,
    Gphoto2,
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
    let mut devices = Vec::new();

    if let Ok(output) = Command::new(gio).args(["mount", "-li"]).output()
        && output.status.success()
    {
        devices.extend(parse_gio_mount_li(&String::from_utf8_lossy(&output.stdout)));
    }

    if let Some(dir) = gvfs_dir {
        merge_gvfs_dir(&mut devices, dir);
    }

    devices
}

pub(crate) fn mounted_devices(dir: &Path) -> Vec<GvfsDevice> {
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

        let (uri, dtype) = uri_from_dirname(name);
        let key = uri.trim_end_matches('/');

        if let Some(dev) = devices
            .iter_mut()
            .find(|d| d.uri.trim_end_matches('/') == key)
        {
            if dev.mount_point.is_none() {
                dev.mount_point = Some(path);
            }

            dev.mounted = true;
        } else {
            devices.push(GvfsDevice {
                name: human_name(name, dtype),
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
    let mut cmd = Command::new(gio);
    cmd.arg("mount");

    match action {
        GvfsAction::Mount(uri) => {
            cmd.arg(uri);
        }
        GvfsAction::Unmount(uri) => {
            cmd.arg("-u").arg(uri);
        }
        GvfsAction::Eject(uri) => {
            cmd.arg("-u").arg("-e").arg(uri);
        }
    }

    let output = cmd.output()?;

    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(map_gio_error(&String::from_utf8_lossy(
            &output.stderr,
        ))))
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
    runtime_gvfs_dir_with(stilra_os::xdg::runtime_dir().as_deref(), || {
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
            return (format!("{scheme}://{}/", decode_percent(host)), dtype);
        }
    }

    (format!("file:///{name}"), GvfsDeviceType::Other)
}

fn decode_percent(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut idx = 0;

    while idx < bytes.len() {
        if bytes[idx] == b'%'
            && idx + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[idx + 1..idx + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            idx += 3;
            continue;
        }

        out.push(bytes[idx]);
        idx += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

fn human_name(name: &str, dtype: GvfsDeviceType) -> String {
    match dtype {
        GvfsDeviceType::Mtp => "Android Phone".into(),
        GvfsDeviceType::Afc => "iPhone".into(),
        GvfsDeviceType::Gphoto2 => "Digital Camera".into(),
        GvfsDeviceType::Other => decode_percent(name),
    }
}

fn device_type_for_uri(uri: &str) -> GvfsDeviceType {
    if uri.starts_with("mtp://") {
        GvfsDeviceType::Mtp
    } else if uri.starts_with("afc://") {
        GvfsDeviceType::Afc
    } else if uri.starts_with("gphoto2://") {
        GvfsDeviceType::Gphoto2
    } else {
        GvfsDeviceType::Other
    }
}

#[derive(Default)]
struct ParseState {
    name: String,
    uri: String,
    path: Option<PathBuf>,
    mounted: bool,
    drive: bool,
}

impl ParseState {
    fn flush(&mut self, devices: &mut Vec<GvfsDevice>) {
        let previous = std::mem::take(self);

        if previous.uri.is_empty() {
            return;
        }

        let name = if previous.name.is_empty() {
            "Device".into()
        } else {
            previous.name
        };

        devices.push(GvfsDevice {
            name,
            device_type: device_type_for_uri(&previous.uri),
            uri: previous.uri,
            mount_point: previous.path,
            mounted: previous.mounted,
        });
    }

    fn begin_record(&mut self, line: &str, devices: &mut Vec<GvfsDevice>) {
        let trimmed = line.trim();
        let nested_volume = !line.starts_with("Volume(") && trimmed.starts_with("Volume(");

        // Only a child volume may inherit the preceding drive's label.
        let parent_name = if self.drive && self.uri.is_empty() && nested_volume {
            std::mem::take(&mut self.name)
        } else {
            String::new()
        };

        self.flush(devices);
        self.drive = trimmed.starts_with("Drive(");
        self.name = parent_name;

        if !trimmed.starts_with("Mount(")
            && self.name.is_empty()
            && let Some((_, label)) = trimmed.split_once(':')
            && !label.trim().is_empty()
        {
            self.name = label.trim().to_string();
        }
    }

    fn set_uri(&mut self, uri: &str) {
        // An activation URI identifies a device; it does not prove a mount.
        if !uri.is_empty() {
            self.uri = uri.to_string();
        }
    }

    fn apply_mount_header(&mut self, trimmed: &str) {
        self.mounted = true;
        let Some((_, rest)) = trimmed.split_once(':') else {
            return;
        };

        let rest = rest.trim();

        if let Some((label, target)) = rest.split_once("->") {
            let label = label.trim();

            if self.name.is_empty() && !label.is_empty() {
                self.name = label.to_string();
            }

            if self.uri.is_empty() {
                self.set_uri(target.trim());
            }
        }
    }
}

pub fn parse_gio_mount_li(output: &str) -> Vec<GvfsDevice> {
    let mut devices = Vec::new();
    let mut state = ParseState::default();

    for line in output.lines() {
        let trimmed = line.trim();
        let top_mount = line.starts_with("Mount(");

        if trimmed.starts_with("Drive(") || trimmed.starts_with("Volume(") || top_mount {
            state.begin_record(line, &mut devices);
        }

        if let Some(name) = trimmed.strip_prefix("Name:").map(str::trim)
            && !name.is_empty()
        {
            state.name = name.to_string();
        }

        if let Some(uri) = trimmed
            .strip_prefix("URI:")
            .or_else(|| trimmed.strip_prefix("Activation URI:"))
            .or_else(|| trimmed.strip_prefix("activation_root="))
            .or_else(|| trimmed.strip_prefix("default_location="))
            .map(str::trim)
        {
            state.set_uri(uri);
        }

        if let Some(path) = trimmed.strip_prefix("Path:").map(str::trim)
            && !path.is_empty()
        {
            state.path = Some(PathBuf::from(path));
            state.mounted = true;
        }

        if trimmed.starts_with("Mount(") {
            state.apply_mount_header(trimmed);
        }
    }

    state.flush(&mut devices);

    devices
}

#[cfg(test)]
mod tests;
