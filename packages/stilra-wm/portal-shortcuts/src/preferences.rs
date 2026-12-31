//! A valid declaration authorizes exactly one app, action and trigger.
use super::trigger::{MAX_FIELD, Trigger};
use std::{collections::BTreeMap, path::Path};

#[derive(Default)]
pub(super) struct Preferences(BTreeMap<(String, String), Grant>);

struct Grant {
    trigger: String,
    keyboard_recorder: bool,
}

impl Grant {
    fn accepts(&self, preferred: &str) -> bool {
        if Trigger::authorizes(&self.trigger, preferred) {
            return true;
        }
        // Only the aliases emitted by the focused Wayland recorder qualify.
        // Preserve the entire modifier policy for the usual chord check.
        if !self.keyboard_recorder {
            return false;
        }
        let key = preferred.rsplit('+').next().unwrap_or_default();
        let button = match key {
            "F13" => "BTN_SIDE",
            "F14" => "BTN_EXTRA",
            _ => return false,
        };
        let prefix = &preferred[..preferred.len() - key.len()];
        Trigger::authorizes(&self.trigger, &format!("{prefix}{button}"))
    }
}

impl Preferences {
    pub(super) fn load() -> Self {
        let mut prefs = Self::default();
        prefs.read(Path::new("/etc/stilra/global-shortcuts"));
        if let Some(home) = stilra_os_api::xdg::config_home() {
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
            if let (Some(app), Some(id), Some(trigger), mode) =
                (fields.next(), fields.next(), fields.next(), fields.next())
                && matches!(mode, None | Some("keyboard-recorder"))
                && fields.next().is_none()
                && [app, id]
                    .iter()
                    .all(|s| !s.is_empty() && s.len() <= MAX_FIELD)
                && Trigger::parse(trigger).is_some()
            {
                self.0.insert(
                    (app.into(), id.into()),
                    Grant {
                        trigger: trigger.into(),
                        keyboard_recorder: mode.is_some(),
                    },
                );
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
            Some(grant) if grant.accepts(preferred) => (grant.trigger.clone(), true),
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

    #[test]
    fn keyboard_recorder_only_accepts_the_matching_alias() {
        let mut p = Preferences::default();
        p.extend("app\tmute\tANY+BTN_EXTRA\tkeyboard-recorder\napp\ttalk\tCTRL+?ALT+BTN_SIDE\tkeyboard-recorder\n");
        let mute = |key| p.propose("app", "mute", None, key);
        for key in ["F14", "Mouse5"] {
            assert_eq!(mute(key), ("ANY+BTN_EXTRA".into(), true));
        }
        for key in ["F13", "CTRL+F14", "Page_Down"] {
            assert_eq!(mute(key), (key.into(), false));
        }
        assert_eq!(
            p.propose("app", "talk", None, "CTRL+F13"),
            ("CTRL+?ALT+BTN_SIDE".into(), true)
        );
        assert!(!p.propose("app", "talk", None, "F13").1);
        p.extend("app\tmute\tANY+BTN_EXTRA\n");
        assert!(!p.propose("app", "mute", None, "F14").1);
    }
}
