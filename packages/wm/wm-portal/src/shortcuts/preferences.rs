//! A valid declaration authorizes exactly one app, action and trigger.
use super::trigger::{MAX_FIELD, Trigger};
use std::{collections::BTreeMap, path::Path};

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
        if let Ok(bytes) = stilra_sys::fs::read_regular_limited(path, 1 << 20)
            && let Ok(text) = std::str::from_utf8(&bytes)
        {
            self.extend(text);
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
        match self.0.get(&(app.into(), id.into())) {
            Some(trigger) if Trigger::authorizes(trigger, preferred) => (trigger.clone(), true),
            // A saved override from an older profile must not turn a different
            // request into the configured button.
            Some(_) => (
                preferred.into(),
                !preferred.is_empty() && remembered == Some(preferred),
            ),
            None => (remembered.unwrap_or(preferred).into(), remembered.is_some()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_config_authorizes_only_the_exact_app_and_action() {
        let mut p = Preferences::default();
        p.extend("discord\tmute\tNOT+A+TRIGGER\n");
        assert_eq!(
            p.propose("discord", "mute", None, "BTN_EXTRA"),
            ("BTN_EXTRA".into(), false)
        );
        p.extend("discord\ttalk\tBTN_SIDE\n");
        assert_eq!(
            p.propose("discord", "talk", None, "BTN_EXTRA"),
            ("BTN_EXTRA".into(), false)
        );
        assert_eq!(
            p.propose("other", "talk", None, "BTN_SIDE"),
            ("BTN_SIDE".into(), false)
        );
        assert_eq!(
            p.propose("discord", "other", None, "BTN_SIDE"),
            ("BTN_SIDE".into(), false)
        );
        p.extend("discord\ttalk\tANY+BTN_SIDE\n");
        assert_eq!(
            p.propose("discord", "talk", Some("F14"), "Mouse4"),
            ("ANY+BTN_SIDE".into(), true)
        );
        assert_eq!(
            p.propose("discord", "talk", None, "BTN_SIDE"),
            ("ANY+BTN_SIDE".into(), true)
        );
        assert_eq!(
            p.propose("other", "talk", Some("F14"), ""),
            ("F14".into(), true)
        );
    }

    #[test]
    fn permission_does_not_replace_a_different_request() {
        let mut p = Preferences::default();
        p.extend("discord\tdiscord-push-to-mute\tANY+BTN_EXTRA\n");
        let propose = |key| {
            p.propose(
                "discord",
                "discord-push-to-mute",
                Some("ANY+BTN_EXTRA"),
                key,
            )
        };
        for key in [
            "Next",
            "Page_Down",
            "BTN_SIDE",
            "CTRL+BTN_EXTRA",
            "",
            "bogus+BTN_EXTRA",
        ] {
            assert_eq!(propose(key), (key.to_owned(), false));
        }
        for key in ["BTN_EXTRA", "Mouse5", "Mouse 5", "ANY+BTN_EXTRA"] {
            assert_eq!(propose(key), ("ANY+BTN_EXTRA".into(), true));
        }
    }
}
