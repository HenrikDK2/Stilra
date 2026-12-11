use std::{
    io,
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
    let mut devices = Vec::new();
    if let Ok(output) = Command::new("gio").arg("mount").arg("-li").output() {
        if output.status.success() {
            devices.extend(parse_gio_mount_li(&String::from_utf8_lossy(&output.stdout)));
        }
    }
    if let Some(gvfs_dir) = runtime_gvfs_dir() {
        if let Ok(entries) = std::fs::read_dir(gvfs_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        let (uri, dtype) = uri_from_dirname(name);
                        if !devices.iter().any(|d| d.uri == uri) {
                            devices.push(GvfsDevice {
                                name: human_name(name, dtype),
                                uri,
                                mount_point: Some(path),
                                mounted: true,
                                device_type: dtype,
                            });
                        } else {
                            for d in &mut devices {
                                if d.uri == uri && d.mount_point.is_none() {
                                    d.mount_point = Some(path.clone());
                                    d.mounted = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    devices
}

pub fn perform(action: &GvfsAction) -> io::Result<String> {
    let mut cmd = Command::new("gio");
    cmd.arg("mount");
    match action {
        GvfsAction::Mount(u) => {
            cmd.arg(u);
        }
        GvfsAction::Unmount(u) => {
            cmd.arg("-u").arg(u);
        }
        GvfsAction::Eject(u) => {
            cmd.arg("-u").arg("-e").arg(u);
        }
    }
    let output = cmd.output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Other,
            map_gio_error(&String::from_utf8_lossy(&output.stderr)),
        ))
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
    let p = path.to_string_lossy();
    if p.contains("gvfs") || p.contains("mtp") || p.contains("afc") {
        stilra_sys::fs::statvfs(path).ok().filter(|s| s.total > 0)
    } else {
        stilra_sys::fs::statvfs(path).ok().filter(|s| s.total > 0)
    }
}

fn runtime_gvfs_dir() -> Option<PathBuf> {
    if let Ok(r) = std::env::var("XDG_RUNTIME_DIR") {
        let p = Path::new(&r).join("gvfs");
        if p.is_dir() {
            return Some(p);
        }
    }
    let uid = unsafe { libc::getuid() };
    let p = PathBuf::from(format!("/run/user/{uid}/gvfs"));
    if p.is_dir() { Some(p) } else { None }
}

fn uri_from_dirname(name: &str) -> (String, GvfsDeviceType) {
    if let Some(host) = name.strip_prefix("mtp:host=") {
        (
            format!("mtp://{}/", decode_percent(host)),
            GvfsDeviceType::Mtp,
        )
    } else if name.starts_with("mtp:") {
        (
            format!("mtp://{}/", decode_percent(name)),
            GvfsDeviceType::Mtp,
        )
    } else if let Some(r) = name.strip_prefix("afc:") {
        (format!("afc://{r}/"), GvfsDeviceType::Afc)
    } else if let Some(r) = name.strip_prefix("gphoto2:") {
        (format!("gphoto2://{r}/"), GvfsDeviceType::Gphoto2)
    } else {
        (format!("file:///{name}"), GvfsDeviceType::Other)
    }
}

fn decode_percent(input: &str) -> String {
    let b = input.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(h) = std::str::from_utf8(&b[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(h, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn human_name(name: &str, dtype: GvfsDeviceType) -> String {
    match dtype {
        GvfsDeviceType::Mtp => "Android Phone".into(),
        GvfsDeviceType::Afc => "iPhone".into(),
        GvfsDeviceType::Gphoto2 => "Digital Camera".into(),
        _ => decode_percent(name),
    }
}

pub fn parse_gio_mount_li(output: &str) -> Vec<GvfsDevice> {
    let mut devices = Vec::new();
    let mut name = String::new();
    let mut uri = String::new();
    let mut path = None;
    let mut mounted = false;
    let mut dtype = GvfsDeviceType::Other;

    for line in output.lines() {
        let t = line.trim();
        if t.starts_with("Drive(") || t.starts_with("Volume(") {
            if !uri.is_empty() {
                devices.push(GvfsDevice {
                    name: if name.is_empty {
                        "Device".into()
                    } else {
                        name.clone()
                    },
                    uri: uri.clone(),
                    mount_point: path.take(),
                    mounted,
                    device_type: dtype,
                });
                uri.clear();
                name.clear();
                mounted = false;
                dtype = GvfsDeviceType::Other;
            }
        }
        if let Some(n) = t.strip_prefix("Name:").map(|s| s.trim()) {
            name = n.to_string();
        }
        if let Some(u) = t
            .strip_prefix("URI:")
            .map(|s| s.trim())
            .or_else(|| t.strip_prefix("Activation URI:").map(|s| s.trim()))
        {
            uri = u.to_string();
            dtype = if u.starts_with("mtp://") {
                GvfsDeviceType::Mtp
            } else if u.starts_with("afc://") {
                GvfsDeviceType::Afc
            } else if u.starts_with("gphoto2://") {
                GvfsDeviceType::Gphoto2
            } else {
                GvfsDeviceType::Other
            };
        }
        if let Some(p) = t.strip_prefix("Path:").map(|s| s.trim()) {
            path = Some(PathBuf::from(p));
            mounted = true;
        }
        if t.starts_with("Mount(") || t.contains("mtp://") || t.contains("afc://") {
            mounted = true;
        }
    }
    if !uri.is_empty() {
        devices.push(GvfsDevice {
            name: if name.is_empty { "Device".into() } else { name },
            uri,
            mount_point: path,
            mounted,
            device_type: dtype,
        });
    }
    devices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_gio() {
        let sample = "Drive(0): Pixel\n  Name: Pixel\n  Volumes:\n    Volume(0): mtp\n      Activation URI: mtp://[usb:1,2]/\n      Path: /run/user/1000/gvfs/mtp:host=%5Busb%3A1%2C2%5D\n";
        let devs = parse_gio_mount_li(sample);
        assert_eq!(devs.len(), 1);
        assert_eq!(devs[0].device_type, GvfsDeviceType::Mtp);
        assert!(devs[0].mounted);
    }

    #[test]
    fn test_errors() {
        assert_eq!(
            map_gio_error("locked"),
            "Unlock phone and allow file transfer"
        );
        assert_eq!(map_gio_error("lockdown"), "Tap Trust on iPhone");
        assert_eq!(map_gio_error("err"), "err");
    }

    #[test]
    fn test_fake_gio() {
        let dir = std::env::temp_dir().join("stilra_test_gio");
        let _ = std::fs::create_dir_all(&dir);
        let gio_path = dir.join("gio");
        std::fs::write(&gio_path, "#!/bin/sh\necho ok\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&gio_path, std::fs::Permissions::from_mode(0o755));
        }
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut new = dir.as_os_str().to_owned();
        new.push(":");
        new.push(old);
        std::env::set_var("PATH", &new);

        assert!(perform(&GvfsAction::Mount("mtp://x".into())).is_ok());
        assert!(perform(&GvfsAction::Unmount("mtp://x".into())).is_ok());
        assert!(perform(&GvfsAction::Eject("mtp://x".into())).is_ok());
    }
}
