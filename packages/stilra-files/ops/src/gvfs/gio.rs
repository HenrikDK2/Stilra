use std::path::PathBuf;

use super::{GvfsDevice, GvfsDeviceType, smb};

fn device_type_for_uri(uri: &str) -> GvfsDeviceType {
    if uri.starts_with("mtp://") {
        GvfsDeviceType::Mtp
    } else if uri.starts_with("afc://") {
        GvfsDeviceType::Afc
    } else if uri.starts_with("gphoto2://") {
        GvfsDeviceType::Gphoto2
    } else if smb::is_uri(uri) {
        GvfsDeviceType::Smb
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
            smb: None,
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
        if !uri.is_empty() && (!smb::is_uri(uri) || smb::safe_userinfo(uri)) {
            self.uri = uri.to_string();
        }
    }

    fn apply_mount_header(&mut self, trimmed: &str) {
        self.mounted = true;
        let Some((_, rest)) = trimmed.split_once(':') else {
            return;
        };

        let rest = rest.trim();

        if let Some((label, target)) = rest.rsplit_once("->") {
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
