use super::{
    AGENT_OWNED, BTreeMap, NOT_REQUIRED, NOT_SAVED, Secrets, Value, identity_key, openvpn, string,
    supported_key,
};

#[derive(Clone, PartialEq, Eq)]
pub(in crate::secret_agent) struct Fields {
    pub required: Vec<Field>,
    pub(super) flags: BTreeMap<String, u32>,
    pub(super) allow_other_vpn_keys: bool,
}

impl Fields {
    pub fn persist(&self, key: &str) -> bool {
        key != openvpn::RESPONSE
            && self.flags.get(key).copied().unwrap_or(0) & (AGENT_OWNED | NOT_SAVED | NOT_REQUIRED)
                == AGENT_OWNED
    }

    pub fn set_dialog_fields(&mut self, mut required: Vec<Field>, hints: &[Value]) {
        for key in hints.iter().filter_map(string) {
            // perf-ok: small bounded `required`; linear scan beats building an index
            if matches!(
                key,
                "password" | "cert-pass" | "http-proxy-password" | openvpn::RESPONSE
            ) && !required.iter().any(|field| field.key == key)
            {
                required.push(Field::new(key.into()));
            }
        }

        self.required = required
            .into_iter()
            .filter(|field| self.flags.get(&field.key).copied().unwrap_or(0) & NOT_REQUIRED == 0)
            .collect();
        self.allow_other_vpn_keys = false;
    }

    pub fn has_missing(&self, values: &Secrets) -> bool {
        (!self.allow_other_vpn_keys || values.is_empty())
            && self.missing_fields(values).next().is_some()
    }

    pub fn missing_fields<'a>(&'a self, values: &'a Secrets) -> impl Iterator<Item = &'a Field> {
        self.required
            .iter()
            .filter(|field| !values.contains_key(&field.key))
    }

    pub fn accepts_storage(&self, setting: &str, key: &str) -> bool {
        self.accepts_supplied(setting, key)
            && self.flags.get(key).copied().unwrap_or(0) & NOT_SAVED == 0
    }

    pub fn accepts_supplied(&self, setting: &str, key: &str) -> bool {
        supported_key(setting, key)
            && key != openvpn::RESPONSE
            && identity_key(setting) != Some(key)
            && self.flags.get(key).copied().unwrap_or(0) & NOT_REQUIRED == 0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(in crate::secret_agent) struct Field {
    pub key: String,
    pub label: String,
    pub echo: bool,
}

impl Field {
    pub fn new(key: String) -> Self {
        let label = match key.as_str() {
            "password" | "psk" | "leap-password" => "Password".into(),
            "wep-key0" | "wep-key1" | "wep-key2" | "wep-key3" => "WEP key".into(),
            "cert-pass" => "Certificate passphrase".into(),
            "private-key-password" | "phase2-private-key-password" => {
                "Private key passphrase".into()
            }
            "challenge-response" => "One-time code".into(),
            "pin" => "PIN".into(),
            _ => key.replace(['-', '_'], " "),
        };

        Self {
            key,
            label,
            echo: false,
        }
    }
}
