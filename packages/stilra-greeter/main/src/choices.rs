//! Selectable local accounts and installed Wayland sessions.

use std::path::PathBuf;

use stilra_desktop::{DesktopEntry, Locale, wayland_sessions};
use stilra_login::Accounts;

pub struct User {
    pub name: String,
    pub label: String,
    /// Heading text: the label, plus the login name when another account shares the label.
    pub shown: String,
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

    let mut users: Vec<User> = names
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
                shown: label.into(),
                home: home.map(PathBuf::from),
                uid: accounts.as_ref().and_then(|accounts| accounts.uid(name)),
            }
        })
        .collect();

    distinguish(&mut users);
    users
}

/// Accounts whose labels read the same would look identical in the sign-in row and heading.
fn distinguish(users: &mut [User]) {
    let labels: Vec<_> = users.iter().map(|user| user.label.to_lowercase()).collect();

    for (user, label) in users.iter_mut().zip(&labels) {
        if user.label != user.name && labels.iter().filter(|other| *other == label).count() > 1 {
            user.shown = format!("{} · {}", user.label, user.name);
        }
    }
}

/// The installed sessions and which one starts.
pub struct Sessions {
    pub list: Vec<Session>,
    pub labels: Vec<String>,
    pub selected: usize,
    /// The row under the cursor while the session menu is open.
    pub menu: Option<usize>,
    /// The session greetd was asked to start.
    pub starting: Option<usize>,
}

impl Sessions {
    pub fn installed() -> Self {
        Self::from_entries(installed())
    }
    fn from_entries(entries: impl IntoIterator<Item = (Session, String)>) -> Self {
        let (list, mut labels): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let mut counts = std::collections::HashMap::new();
        for label in &labels {
            *counts.entry(label.to_lowercase()).or_insert(0) += 1;
        }

        for (label, session) in labels.iter_mut().zip(&list) {
            if counts[&label.to_lowercase()] > 1 {
                label.push_str(" · ");
                label.push_str(&session.id);
            }
        }

        Self {
            list,
            labels,
            selected: 0,
            menu: None,
            starting: None,
        }
    }

    pub fn current(&self) -> &Session {
        &self.list[self.selected]
    }

    /// Selects the session a user last chose, or the first without one.
    pub fn recall(&mut self, id: Option<&str>) {
        self.selected = id
            .and_then(|id| self.list.iter().position(|session| session.id == id))
            .unwrap_or(0);
    }
}

fn installed() -> Vec<(Session, String)> {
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
        if let Some(user) = self.accounts.current() {
            self.remember.save(&user.name, &self.sessions.current().id);
        }

        // Match the request greetd accepted, not a later selection change.
        if let Some(notification) = handoff
            && let Some(index) = self.sessions.starting
            && self.sessions.list[index].is_stilra()
        {
            notification.started_stilra(self.ending);
        }
    }
}

#[cfg(test)]
mod tests;
