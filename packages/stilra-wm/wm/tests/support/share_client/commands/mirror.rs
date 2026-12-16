//! Commands that mirror portal state to wm: grants and GlobalShortcuts.
use super::{Driver, Outcome};

impl Driver {
    /// `grant ID APPKEY LABEL MODE`, `ungrant ID`, `shortcut SESSION ID TRIGGER`
    /// and `unshortcuts SESSION`.
    pub(super) fn mirror(&mut self, words: &[&str]) -> Outcome<String> {
        match words {
            ["grant", id, app_key, label, mode] => {
                let (id, app_key, label) = ((*id).to_owned(), (*app_key).to_owned(), *label);
                self.share
                    .grant(id, app_key, label.to_owned(), mode.parse()?);
            }
            ["ungrant", id] => self.share.grant_removed((*id).to_owned()),
            ["shortcut", session, id, trigger] => {
                let (session, id) = ((*session).to_owned(), (*id).to_owned());
                self.share.bind_shortcut(session, id, (*trigger).to_owned());
            }
            ["unshortcuts", session] => self.share.unbind_shortcuts((*session).to_owned()),
            _ => return Ok(format!("error {}", words.first().unwrap_or(&""))),
        }

        self.acknowledge()
    }
}
