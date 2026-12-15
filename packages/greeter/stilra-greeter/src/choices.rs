//! Selectable local accounts and installed Wayland sessions.

use std::path::PathBuf;

use stilra_desktop::{DesktopEntry, Locale, wayland_sessions};
use stilra_login::Accounts;

pub struct User {
    pub name: String,
    pub label: String,
    pub home: Option<PathBuf>,
    pub uid: Option<u32>,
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
                uid: accounts.as_ref().and_then(|accounts| accounts.uid(name)),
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

impl Session {
    /// Match the exact session submitted to greetd, including the built-in
    /// fallback. A desktop label, wrapper or extra argument alone is insufficient.
    pub fn is_stilra(&self) -> bool {
        self.id == "stilra" && self.desktop == "wm" && self.command == ["stilra-session"]
    }
}

impl super::App {
    pub(super) fn accepted_session(&self, handoff: Option<stilra_login::greeter::Notification>) {
        if let Some(user) = self.other.as_ref().or_else(|| self.users.get(self.user)) {
            self.remember
                .save(&user.name, &self.sessions[self.session].id);
        }

        // Match the request greetd accepted, not a later selection change.
        if let Some(notification) = handoff
            && let Some(index) = self.starting_session
            && self.sessions[index].is_stilra()
        {
            notification.started_stilra();
        }
    }
}

#[test]
fn only_the_stock_stilra_session_requests_handoff() {
    let entry =
        DesktopEntry::parse("stilra", stilra_desktop::STILRA_SESSION, &Locale::default()).unwrap();
    let mut session = Session {
        command: entry.command(&[]).unwrap(),
        id: entry.id,
        desktop: entry.desktop_names.join(":"),
    };
    assert!(session.is_stilra());
    session.id = "different".into();
    assert!(!session.is_stilra());
    session.id = "stilra".into();
    session.desktop = "another".into();
    assert!(!session.is_stilra());
    session.desktop = "wm".into();
    session.command.push("--other".into());
    assert!(!session.is_stilra());
    session.command = vec!["different-session".into()];
    assert!(!session.is_stilra());
}
