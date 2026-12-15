//! Compare the installed Nix declarations, Samba's effective settings and
//! usershare inventory. A managed operation cannot replace an external export.
use std::{collections::BTreeMap, path::Path, process::Command, time::Duration};
use stilra_os::permissions::verified_tool;
use stilra_samba_admin::{CONFIG, Error, Export, FILE, STATIC};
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
    let users = share
        .readers
        .iter()
        .chain(&share.writers)
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    let writers = share.writers.join(" ");
    value("path") == share.path.to_str()
        && value("valid users") == Some(users.as_str())
        && value("write list") == Some(writers.as_str())
        && [
            "guest ok",
            "guest only",
            "wide links",
            "follow symlinks",
            "printable",
            "inherit permissions",
            "inherit acls",
        ]
        .iter()
        .all(|k| value(k) == Some("No"))
        && ["available", "read only"]
            .iter()
            .all(|k| value(k) == Some("Yes"))
        && [
            "admin users",
            "force user",
            "force group",
            "read list",
            "root preexec",
            "root postexec",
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

fn effective(rows: &Catalog, items: &[Export]) -> Result<(), Error> {
    let global = rows.get("global").ok_or(Error::Unavailable)?;
    let setting = |key| global.get(key).map(String::as_str);
    if setting("registry shares") != Some("No")
        || setting("domain logons") != Some("No")
        || setting("username map") != Some("")
        || setting("username map script") != Some("")
        || !matches!(setting("server role"), Some("standalone server" | "auto"))
        || !matches!(setting("security"), Some("USER" | "AUTO"))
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
mod tests {
    use super::*;
    fn row() -> Export {
        Export {
            owner: "alex".into(),
            path: "/home/alex/Private".into(),
            name: "Shared".into(),
            readers: vec!["bob".into()],
            writers: vec!["alex".into()],
        }
    }
    #[test]
    fn opt_in_requires_the_exact_disabled_include_marker() {
        let text = format!(
            "[global]\n[stilra-managed-exports]\n-valid = no\ndirectory = /var/empty\ninclude = {FILE}\n[other]\npath=/srv/data\n"
        );
        assert!(has_marker(&text));
        for other in [
            text.replace("-valid = no", "-valid = yes"),
            text.replace(FILE, "/tmp/other"),
            text.replace("stilra-managed-exports", "global"),
            text.replace("[other]", "include = /tmp/other"),
        ] {
            assert!(!has_marker(&other));
        }
    }
    #[test]
    fn static_exports_reserve_names_and_paths() {
        for data in [
            r#"[{"name":"SHARED","path":"/other"}]"#,
            r#"[{"name":"other","path":"/home/alex/Private"}]"#,
        ] {
            assert_eq!(
                declarations(data.as_bytes(), &[row()]),
                Err(Error::Conflict)
            );
        }
        assert_eq!(declarations(b"[]", &[row()]), Ok(()));
        assert_eq!(declarations(b"{}", &[row()]), Err(Error::Unavailable));
    }
    #[test]
    fn samba_must_report_the_expected_effective_restrictions() {
        let text = "[global]\nregistry shares = No\ndomain logons = No\nusername map =\nusername map script =\nserver role = auto\nsecurity = USER\nroot preexec =\nroot postexec =\ninherit permissions = No\ninherit acls = No\nadmin users =\nforce user =\nforce group =\nread list =\nguest ok = No\nguest only = No\nwide links = No\nprintable = No\navailable = Yes\nread only = Yes\n[Shared]\npath = /home/alex/Private\nvalid users = bob alex\nwrite list = alex\ncreate mask = 0600\nforce create mode = 0600\ndirectory mask = 0700\nforce directory mode = 0700\nfollow symlinks = No\n";
        assert_eq!(effective(&catalog(text).unwrap(), &[row()]), Ok(()));
        for mismatch in [
            "guest ok = Yes",
            "valid users = bob",
            "read only = No",
            "write list = bob alex",
            "force group = staff",
            "follow symlinks = Yes",
            "directory mask = 0777",
        ] {
            let invalid = format!("{text}{mismatch}\n");
            assert_eq!(
                effective(&catalog(&invalid).unwrap(), &[row()]),
                Err(Error::Changed)
            );
        }
    }
}
