use super::{Profile, Secret, VPN, identity_key, string, strings, supported_key};

impl Profile<'_> {
    pub fn saved(&self) -> Vec<(String, String, Secret)> {
        let mut saved = Vec::new();

        for (&setting, props) in &self.settings {
            let Some(fields) = self.request(setting, &[]) else {
                continue;
            };
            let before = saved.len();

            if setting == VPN {
                let values = props
                    .get("secrets")
                    .and_then(|value| strings(value))
                    .unwrap_or_default();

                for (key, secret) in values {
                    if key != "username" && fields.persist(key) {
                        saved.push((setting.into(), key.into(), secret.into()));
                    }
                }
            } else {
                for (&key, value) in props {
                    if supported_key(setting, key)
                        && fields.persist(key)
                        && let Some(secret) = string(value)
                    {
                        saved.push((setting.into(), key.into(), secret.into()));
                    }
                }
            }

            // Identity belongs to this setting's remembered credentials, never
            // to an identity-only update or another setting's saved secrets.
            if saved.len() > before
                && let Some(key) = identity_key(setting)
                && let Some(identity) = self.identity(setting).filter(|value| !value.is_empty())
            {
                saved.push((setting.into(), key.into(), identity.into()));
            }
        }

        saved
    }
}
