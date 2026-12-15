//! Compare the installed Nix declarations, Samba's effective settings and
//! usershare inventory. A managed operation cannot replace an external export.
use std::{collections::BTreeMap, path::Path, process::Command, time::Duration};
use stilra_os::permissions::verified_tool;
use stilra_samba_admin::{CHECK, CONFIG, Error, Export, FILE, STATIC, VETO};
use stilra_sys::process_output::run_timeout;

const LIMIT: usize = 1024 * 1024;
type Section = BTreeMap<String, String>;
type Catalog = BTreeMap<String, Section>;

fn read(path: &str) -> Result<Vec<u8>, Error> {
    let trusted = verified_tool(Path::new(path)).map_err(|_| Error::Unavailable)?;
    stilra_sys::fs::read_regular_limited(&trusted, LIMIT as u64).map_err(|_| Error::Unavailable)
}

pub(super) fn command(path: Option<&str>) -> Result<Command, Error> {
    let trusted = verified_tool(Path::new(path.ok_or(Error::Unavailable)?))
        .map_err(|_| Error::Unavailable)?;
    let mut command = Command::new(trusted);
    command
        .env_clear()
        .env("LC_ALL", "C.UTF-8")
        .current_dir("/")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    Ok(command)
}

pub(super) fn tool(path: Option<&str>, args: &[&str]) -> Result<String, Error> {
    let mut command = command(path)?;
    command.args(args);
    let (status, bytes) = run_timeout(command, Duration::from_secs(5), || false, LIMIT + 1)
        .map_err(|_| Error::Failed)?;
    if !status.success() || bytes.len() > LIMIT {
        return Err(Error::Failed);
    }
    String::from_utf8(bytes).map_err(|_| Error::Failed)
}

pub(super) fn reload() -> Result<(), Error> {
    tool(
        option_env!("STILRA_SMBCONTROL"),
        &["-s", CONFIG, "smbd", "reload-config"],
    )
    .map(|_| ())
}

fn catalog(text: &str) -> Result<Catalog, Error> {
    let mut rows = Catalog::new();
    let mut current = None;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with(['#', ';']))
    {
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            let key = name.trim().to_lowercase();
            if rows.insert(key.clone(), Section::new()).is_some() {
                return Err(Error::Conflict);
            }
            current = rows.get_mut(&key);
        } else {
            let (key, value) = line.split_once('=').ok_or(Error::Unavailable)?;
            let row = current.as_deref_mut().ok_or(Error::Unavailable)?;
            row.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    Ok(rows)
}

pub(super) fn configured() -> Result<(), Error> {
    let raw = read(CONFIG)?;
    let text = std::str::from_utf8(&raw).map_err(|_| Error::Unavailable)?;
    if !has_marker(text) || read(STATIC)?.is_empty() {
        return Err(Error::Unavailable);
    }
    Ok(())
}

fn has_marker(text: &str) -> bool {
    let mut marker = false;
    let mut found = false;
    let mut disabled = false;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with(['#', ';']))
    {
        if line.starts_with('[') {
            marker = line == "[stilra-managed-exports]";
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let key = key.trim().to_ascii_lowercase();
        if key == "include" {
            if found || !marker || !disabled || value.trim() != FILE {
                return false;
            }
            found = true;
        } else if marker {
            if found {
                return false;
            }
            if key == "-valid" {
                disabled = matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "no" | "false" | "0"
                );
            }
        }
    }
    found
}

fn conflict(items: &[Export], name: &str, path: &str) -> bool {
    items
        .iter()
        .any(|e| e.name.eq_ignore_ascii_case(name.trim()) || e.path == Path::new(path))
}

fn declarations(bytes: &[u8], items: &[Export]) -> Result<(), Error> {
    let Ok(stilra_json::Value::List(rows)) = stilra_json::parse(bytes) else {
        return Err(Error::Unavailable);
    };
    for row in rows {
        let name = row.get("name").as_str().ok_or(Error::Unavailable)?;
        let path = row.get("path").as_str().ok_or(Error::Unavailable)?;
        if conflict(items, name, path) {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}

fn restricted(global: &Section, row: &Section, share: &Export) -> bool {
    let value = |key: &str| row.get(key).or_else(|| global.get(key)).map(String::as_str);
    let is =
        |key: &str, expected: &str| value(key).is_some_and(|v| v.eq_ignore_ascii_case(expected));
    let users = share.people().join(" ");
    let writers = share.writers.join(" ");
    value("path") == share.path.to_str()
        && value("force user") == Some(share.owner.as_str())
        && value("valid users") == Some(users.as_str())
        && value("write list") == Some(writers.as_str())
        && value("veto files") == Some(VETO)
        && value("root preexec") == Some(CHECK)
        && is("available", if users.is_empty() { "No" } else { "Yes" })
        && [
            "guest ok",
            "guest only",
            "wide links",
            "follow symlinks",
            "printable",
            "inherit permissions",
            "inherit acls",
            "browseable",
            "delete veto files",
        ]
        .iter()
        .all(|k| is(k, "No"))
        && ["read only", "hide dot files", "root preexec close"]
            .iter()
            .all(|k| is(k, "Yes"))
        && [
            "admin users",
            "force group",
            "read list",
            "root postexec",
            "preexec",
            "postexec",
        ]
        .iter()
        .all(|k| value(k) == Some(""))
        && ["create mask", "force create mode"]
            .iter()
            .all(|k| value(k) == Some("0600"))
        && ["directory mask", "force directory mode"]
            .iter()
            .all(|k| value(k) == Some("0700"))
}

/// The hardened globals from the NixOS module. Spellings follow testparm.
fn hardened(setting: impl Fn(&str) -> Option<String>) -> bool {
    let one_of = |key: &str, allowed: &[&str]| {
        setting(key).is_some_and(|v| allowed.iter().any(|a| v.eq_ignore_ascii_case(a)))
    };
    one_of(
        "server min protocol",
        &["SMB3", "SMB3_00", "SMB3_02", "SMB3_11"],
    ) && one_of("server smb encrypt", &["required", "mandatory", "forced"])
        && one_of("server signing", &["required", "mandatory"])
        && one_of("ntlm auth", &["ntlmv2-only", "disabled"])
        && one_of("lanman auth", &["No"])
        && one_of("restrict anonymous", &["2"])
        && one_of("map to guest", &["Never"])
        && one_of("disable netbios", &["Yes"])
        && one_of("load printers", &["No"])
        && one_of("server multi channel support", &["No"])
        // Samba 4.25 reports these under their newer names.
        && (one_of("server smb transports", &["445"]) || one_of("smb ports", &["445"]))
        && (one_of("smb1 unix extensions", &["No"]) || one_of("unix extensions", &["No"]))
        && one_of("smb3 unix extensions", &["No"])
}

fn effective(rows: &Catalog, items: &[Export]) -> Result<(), Error> {
    let global = rows.get("global").ok_or(Error::Unavailable)?;
    let setting = |key| global.get(key).map(String::as_str);
    if setting("registry shares") != Some("No")
        || setting("domain logons") != Some("No")
        || setting("username map") != Some("")
        || setting("username map script") != Some("")
        || !matches!(setting("server role"), Some("standalone server" | "auto"))
        || !matches!(setting("security"), Some("USER" | "AUTO"))
        || !hardened(|key| global.get(key).cloned())
    {
        return Err(Error::Unavailable);
    }
    for share in items {
        let row = rows
            .get(&share.name.to_ascii_lowercase())
            .ok_or(Error::Changed)?;
        if !restricted(global, row, share) {
            return Err(Error::Changed);
        }
    }
    Ok(())
}

pub(super) fn validate(current: &[Export], proposed: &[Export]) -> Result<(), Error> {
    let fixed = read(STATIC)?;
    declarations(&fixed, current)?;
    declarations(&fixed, proposed)?;
    let rows = catalog(&tool(
        option_env!("STILRA_TESTPARM"),
        &["-s", "-v", CONFIG],
    )?)?;
    effective(&rows, current)?;
    for (name, row) in &rows {
        if !current.iter().any(|e| e.name.eq_ignore_ascii_case(name))
            && conflict(proposed, name, row.get("path").map_or("", String::as_str))
        {
            return Err(Error::Conflict);
        }
    }
    let limit = rows["global"]
        .get("usershare max shares")
        .and_then(|s| s.parse::<u32>().ok())
        .ok_or(Error::Unavailable)?;
    if limit > 0 {
        let listing = tool(
            option_env!("STILRA_NET"),
            &["-s", CONFIG, "usershare", "info", "--long"],
        )?;
        for (name, row) in catalog(&listing)? {
            let path = row.get("path").ok_or(Error::Failed)?;
            if conflict(proposed, &name, path) || conflict(current, &name, path) {
                return Err(Error::Conflict);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
