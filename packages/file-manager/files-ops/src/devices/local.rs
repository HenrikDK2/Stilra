//! Optional Samba exports. A local folder is not a mount and cannot be ejected.
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
    time::Duration,
};

use stilra_os::mountinfo::Mount;
use stilra_sys::{process_output::run_timeout, time::monotonic_ns};

use super::visible_point;

pub mod sharing;

const CONFIG: &str = "/etc/samba/smb.conf";
const OUTPUT_LIMIT: usize = 1024 * 1024;
const REFRESH_NS: u64 = 5_000_000_000;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LocalShare {
    pub name: String,
    pub path: PathBuf,
}

static EXPORTS: Mutex<Option<(u64, Vec<LocalShare>)>> = Mutex::new(None);

/// Called on the device worker. Coalesce bursts of mount notifications but
/// recheck visibility and local permissions against every new mount snapshot.
pub fn local_shares(mounts: &[Mount], hidden: &[String]) -> Vec<LocalShare> {
    if !Path::new(CONFIG).is_file() {
        return Vec::new();
    }

    let Ok(mut cache) = EXPORTS.lock() else {
        return Vec::new();
    };
    if cache
        .as_ref()
        .is_none_or(|(time, _)| monotonic_ns().saturating_sub(*time) >= REFRESH_NS)
    {
        let shares = configured(
            &output("testparm", &["-s", CONFIG]).unwrap_or_default(),
            || {
                // Without -l, Samba lists only usershares owned by this user.
                output("net", &["-s", CONFIG, "usershare", "info"]).unwrap_or_default()
            },
        );
        *cache = Some((monotonic_ns(), shares));
    }
    let shares = cache
        .as_ref()
        .map(|(_, rows)| rows.clone())
        .unwrap_or_default();
    drop(cache);
    accessible(shares, mounts, hidden)
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).env("LC_ALL", "C.UTF-8");
    match run_timeout(command, Duration::from_secs(1), || false, OUTPUT_LIMIT + 1) {
        Ok((status, bytes)) if status.success() && bytes.len() <= OUTPUT_LIMIT => {
            String::from_utf8(bytes).ok()
        }
        _ => None,
    }
}

#[derive(Clone, Default)]
struct Options {
    unavailable: bool,
    hidden: bool,
    printer: bool,
}

impl Options {
    fn set(&mut self, key: &str, value: &str) {
        let yes = value.eq_ignore_ascii_case("yes");
        match key {
            "available" => self.unavailable = !yes,
            "browseable" | "browsable" => self.hidden = !yes,
            "printable" | "print ok" => self.printer = yes,
            _ => {}
        }
    }
}

struct Section<'a> {
    name: &'a str,
    path: &'a str,
    options: Options,
    acl: &'a str,
    guest: &'a str,
}

impl Section<'_> {
    fn share(&self) -> Option<LocalShare> {
        let name = self.name;
        if self.options.hidden
            || self.options.unavailable
            || self.options.printer
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "" | "homes" | "printers" | "global"
            )
            || name.ends_with('$')
            || name.contains(['%', '/'])
            || name.chars().any(char::is_control)
            || self.path.contains('%')
            || !Path::new(self.path).is_absolute()
        {
            return None;
        }
        Some(LocalShare {
            name: name.into(),
            path: self.path.into(),
        })
    }
}

// Read Samba's normalized output, not raw smb.conf with its includes,
// substitutions and aliases. Usershare output uses the same section form.
fn sections<'a>(text: &'a str, defaults: &Options) -> Vec<Section<'a>> {
    let mut defaults = defaults.clone();
    let mut rows = Vec::new();
    let mut lines = text.lines().map(str::trim_start).peekable();
    while let Some(header) = lines.next() {
        let Some(name) = header
            .trim_end()
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
        else {
            continue;
        };
        let mut options = defaults.clone();
        let (mut path, mut acl, mut guest) = ("", "", "");
        while let Some(line) = lines.next_if(|line| !line.starts_with('[')) {
            if let Some((key, value)) = line.split_once('=') {
                match key.trim() {
                    "path" => path = value.trim_start(),
                    "usershare_acl" => acl = value.trim(),
                    "guest_ok" => guest = value.trim(),
                    key => options.set(key, value.trim()),
                }
            }
        }
        if name.eq_ignore_ascii_case("global") {
            defaults = options.clone();
        }
        rows.push(Section {
            name,
            path,
            acl,
            guest,
            options,
        });
    }
    rows
}

fn configured(config: &str, usershares: impl FnOnce() -> String) -> Vec<LocalShare> {
    let rows = sections(config, &Options::default());
    if !rows
        .iter()
        .any(|row| row.name.eq_ignore_ascii_case("global"))
    {
        return Vec::new();
    }
    let mut shares: Vec<_> = rows.iter().filter_map(Section::share).collect();
    if let Some(defaults) = usershare_defaults(config, &rows) {
        shares.extend(
            sections(&usershares(), defaults)
                .iter()
                .filter_map(Section::share),
        );
    }
    shares
}

// net reports path and access only. Visibility comes from the configured
// template or the effective defaults, just as when smbd loads the share.
fn usershare_defaults<'a>(config: &str, rows: &'a [Section<'_>]) -> Option<&'a Options> {
    let mut template = rows
        .iter()
        .find(|row| row.name.eq_ignore_ascii_case("global"))?;
    for (key, value) in config.lines().filter_map(|line| line.split_once('=')) {
        match key.trim() {
            "usershare max shares" if value.trim() == "0" => return None,
            "usershare template share" if !value.trim().is_empty() => {
                template = rows
                    .iter()
                    .find(|row| row.name.eq_ignore_ascii_case(value.trim()))?;
            }
            _ => {}
        }
    }
    let options = &template.options;
    (!options.hidden && !options.unavailable && !options.printer).then_some(options)
}

fn accessible(shares: Vec<LocalShare>, mounts: &[Mount], hidden: &[String]) -> Vec<LocalShare> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for mut share in shares {
        if !local(&share.path, mounts, hidden) {
            continue;
        }
        let Ok(path) = fs::canonicalize(&share.path) else {
            continue;
        };
        if !local(&path, mounts, hidden)
            || fs::read_dir(&path).is_err()
            || !path.join(".").is_dir()
            || !seen.insert(path.clone())
        {
            continue;
        }
        share.path = path;
        rows.push(share);
    }
    rows.sort_by_cached_key(|share| share.name.to_lowercase());
    rows
}

fn local(path: &Path, mounts: &[Mount], hidden: &[String]) -> bool {
    visible_point(path, hidden)
        && mounts
            .iter()
            .filter(|mount| path.starts_with(&mount.point))
            .max_by_key(|mount| mount.point.components().count())
            .is_some_and(|mount| {
                !matches!(
                    mount.filesystem.as_str(),
                    "nfs" | "nfs4" | "cifs" | "smb3" | "autofs" | "9p" | "ceph"
                ) && !mount.filesystem.starts_with("fuse")
            })
}

#[cfg(test)]
mod tests;
