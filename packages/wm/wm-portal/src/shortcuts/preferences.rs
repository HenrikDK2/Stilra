//! NixOS and Home Manager propose triggers. An approval always covers only
//! the exact trigger the user saw, including its modifier policy.
use super::trigger::{MAX_FIELD, Trigger};
use std::{collections::BTreeMap, fs, path::Path};

#[derive(Default)]
pub(super) struct Preferences(BTreeMap<(String, String), String>);

impl Preferences {
    pub(super) fn load() -> Self {
        let mut prefs = Self::default();
        prefs.read(Path::new("/etc/stilra/global-shortcuts"));
        if let Some(home) = stilra_os::xdg::config_home() {
            prefs.read(&home.join("stilra/global-shortcuts"));
        }
        prefs
    }

    fn read(&mut self, path: &Path) {
        if let Ok(text) = fs::read_to_string(path) {
            self.extend(&text);
        }
    }

    fn extend(&mut self, text: &str) {
        for line in text.lines() {
            let mut fields = line.split('\t');
            if let (Some(app), Some(id), Some(trigger), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
                && [app, id]
                    .iter()
                    .all(|s| !s.is_empty() && s.len() <= MAX_FIELD)
                && Trigger::parse(trigger).is_some()
            {
                self.0.insert((app.into(), id.into()), trigger.into());
            }
        }
    }

    pub(super) fn propose(
        &self,
        app: &str,
        id: &str,
        remembered: Option<&str>,
        preferred: &str,
    ) -> (String, bool) {
        let trigger = self
            .0
            .get(&(app.into(), id.into()))
            .map(String::as_str)
            .or(remembered)
            .unwrap_or(preferred);
        (trigger.into(), remembered == Some(trigger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_preferences_require_new_approval() {
        let mut p = Preferences::default();
        p.extend("discord\ttalk\tBTN_SIDE\n");
        p.extend("discord\ttalk\tANY+BTN_SIDE\n");
        assert_eq!(
            p.propose("discord", "talk", Some("F14"), ""),
            ("ANY+BTN_SIDE".into(), false)
        );
        assert_eq!(
            p.propose("discord", "talk", Some("ANY+BTN_SIDE"), ""),
            ("ANY+BTN_SIDE".into(), true)
        );
        assert_eq!(
            p.propose("other", "talk", Some("F14"), ""),
            ("F14".into(), true)
        );
    }
}
