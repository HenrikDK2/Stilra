//! Saves app pins in the shared configuration.

use std::{io, path::Path};

use crate::{Content, State, config};
use stilra_desktop::AppGroup;

pub(crate) enum Edit {
    Insert { key: String, before: Option<String> },
    Remove(String),
}

impl State {
    pub(crate) fn edit_pin(
        &mut self,
        content: &mut Content,
        path: Option<&Path>,
        output: u32,
        edit: Edit,
    ) {
        let Some(path) = path else {
            return;
        };

        let apps = self
            .screens
            .get_mut(output)
            .and_then(|screen| screen.rail.as_ref());
        let current = config::load(Some(path));
        let Some(mut ids) = current
            .dock
            .or_else(|| apps.map(|rail| bookmarks(&rail.plan.apps)))
        else {
            return;
        };

        let key = match &edit {
            Edit::Insert { key, .. } | Edit::Remove(key) => key,
        };

        ids.retain(|id| id != key && content.dock.app_key(id) != *key);

        if let Edit::Insert { key, before } = edit {
            if !valid_dock_key(&key) {
                stilra_log::warn!("app", "dock pin: rejected invalid app key");
                return;
            }
            let slot = before
                .and_then(|anchor| ids.iter().position(|id| content.dock.app_key(id) == anchor))
                .unwrap_or(ids.len());
            ids.insert(slot, key);
        }

        match set_dock(path, &ids) {
            Ok(()) => {
                content.dock.reload();
                self.apply_config(content, config::load(Some(path)));
                self.desktop.changed = true;
            }
            Err(error) => stilra_log::warn!("app", "dock pin: {}: {error}", path.display()),
        }
    }
}

fn bookmarks(apps: &[AppGroup]) -> Vec<String> {
    apps.iter()
        .filter(|app| app.bookmarked)
        .map(|app| app.key.clone())
        .collect()
}

/// Dock keys are written unquoted as whitespace-separated tokens into `panel { dock = ... }`.
fn valid_dock_key(key: &str) -> bool {
    !key.is_empty()
        && !key.contains(|c: char| c.is_whitespace() || c.is_control() || "#{}\"\\=".contains(c))
}

fn set_dock(path: &Path, ids: &[String]) -> io::Result<()> {
    if ids.iter().any(|id| !valid_dock_key(id)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid dock key",
        ));
    }

    let value = if ids.is_empty() {
        "\"\"".to_owned()
    } else {
        ids.join(" ")
    };

    stilra_config::edit_file(path, "panel", &[("dock", value)])
        .map(|_| ())
        .map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::{set_dock, valid_dock_key};
    use std::fs;

    #[test]
    fn dock_keys_reject_config_injection_characters() {
        assert!(valid_dock_key("org.mozilla.firefox"));
        assert!(valid_dock_key("foot"));
        for bad in [
            "",
            "app\nstartup = evil",
            "app\rstartup = evil",
            "app}\nexec = evil\npanel {",
            "app # comment",
            "app\"quoted",
            "app\\slash",
            "app=val",
            "app\0nul",
        ] {
            assert!(!valid_dock_key(bad), "must reject {bad:?}");
        }
    }

    #[test]
    fn set_dock_rejects_malicious_key_without_modifying_config() {
        let dir = std::env::temp_dir().join(format!("stilra-pin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stilra.conf");
        let original = "panel {\n    dock = foot\n}\n";
        fs::write(&path, original).unwrap();

        for bad in [
            "evil}\nstartup = /bin/sh\npanel {",
            "evil # comment",
            "evil}other",
        ] {
            let err = set_dock(&path, &["foot".into(), bad.into()]);
            assert!(err.is_err(), "set_dock must reject {bad:?}");
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }

        set_dock(&path, &["foot".into(), "org.mozilla.firefox".into()]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "panel {\n    dock = foot org.mozilla.firefox\n}\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
