//! Selectable local accounts and installed Wayland sessions.

use std::path::PathBuf;

use stilra_desktop::{DesktopEntry, Locale, wayland_sessions};
use stilra_login::Accounts;

pub struct User {
    pub name: String,
    pub label: String,
    pub home: Option<PathBuf>,
}

pub struct Session {
    pub id: String,
    pub command: Vec<String>,
    pub desktop: String,
}

pub fn users() -> Vec<User> {
    let accounts = Accounts::local().ok();
    let configured = std::env::var("STILRA_GREETER_USERS").ok();

    let mut names: Vec<_> = match &configured {
        Some(list) => list.split_whitespace().collect(),
        None => accounts.iter().flat_map(Accounts::users).collect(),
    };

    names.sort_unstable();
    names.dedup();

    names
        .into_iter()
        .map(|name| {
            let label = accounts
                .as_ref()
                .and_then(|accounts| accounts.display_name(name))
                .unwrap_or(name);
            let home = accounts.as_ref().and_then(|accounts| accounts.home(name));

            User {
                name: name.into(),
                label: label.into(),
                home: home.map(PathBuf::from),
            }
        })
        .collect()
}

pub fn sessions() -> Vec<(Session, String)> {
    let mut installed = wayland_sessions();

    if !installed.iter().any(|entry| entry.id == "stilra") {
        let entry = DesktopEntry::parse(
            "stilra",
            "[Desktop Entry]\nName=Stilra\nExec=stilra-session\nDesktopNames=wm\n",
            &Locale::default(),
        )
        .expect("built-in Stilra session");
        installed.push(entry);
    }

    installed.sort_by(|left, right| {
        (left.id != "stilra", &left.name).cmp(&(right.id != "stilra", &right.name))
    });

    installed
        .into_iter()
        .filter_map(|entry| {
            Some((
                Session {
                    id: entry.id.clone(),
                    command: entry.command(&[])?,
                    desktop: if entry.desktop_names.is_empty() {
                        entry.id
                    } else {
                        entry.desktop_names.join(":")
                    },
                },
                entry.name,
            ))
        })
        .collect()
}
