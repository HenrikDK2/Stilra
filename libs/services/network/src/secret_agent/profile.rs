mod fields;
mod secret;
pub(super) use secret::Secret;

pub(super) use fields::{Field, Fields};

use std::collections::BTreeMap;
use stilra_dbus::{Type, Value};

use super::openvpn;

pub(super) const VPN: &str = "vpn";
const WIFI: &str = "802-11-wireless-security";
pub(super) const EAP: &str = "802-1x";
const AGENT_OWNED: u32 = 1;
pub(super) const NOT_SAVED: u32 = 2;
const NOT_REQUIRED: u32 = 4;

pub(super) type Secrets = BTreeMap<String, Secret>;
type Properties<'a> = BTreeMap<&'a str, &'a Value>;

pub(super) struct Profile<'a> {
    pub uuid: &'a str,
    pub name: &'a str,
    settings: BTreeMap<&'a str, Properties<'a>>,
}

impl<'a> Profile<'a> {
    pub fn parse(value: &'a Value) -> Option<Self> {
        let Value::Array(kind, entries) = value else {
            return None;
        };

        if kind.signature() != "{sa{sv}}" {
            return None;
        }

        let mut settings = BTreeMap::new();

        for entry in entries {
            let Value::Entry(key, props) = entry else {
                return None;
            };

            settings.insert(string(key)?, props.as_dict_sv().ok()?);
        }

        let connection = settings.get("connection")?;
        let uuid = string(connection.get("uuid")?)?;

        if uuid.is_empty() {
            return None;
        }

        let name = connection
            .get("id")
            .and_then(|value| string(value))
            .unwrap_or(uuid);

        Some(Self {
            uuid,
            name,
            settings,
        })
    }

    pub fn request(&self, setting: &str, hints: &[Value]) -> Option<Fields> {
        let props = self.settings.get(setting)?;
        let data = props
            .get("data")
            .and_then(|value| strings(value))
            .unwrap_or_default();
        let mut flags = BTreeMap::new();

        if setting == VPN {
            for (&key, &value) in &data {
                if let Some(key) = key.strip_suffix("-flags")
                    && let Ok(flag) = value.parse::<u32>()
                {
                    flags.insert(key.to_owned(), flag);
                }
            }
        } else {
            for (key, value) in props {
                if let (Some(key), Value::U32(flag)) = (key.strip_suffix("-flags"), value) {
                    flags.insert(key.to_owned(), *flag);
                }
            }
        }

        let mut required: Vec<String> = hints
            .iter()
            .filter_map(string)
            .filter(|key| supported_key(setting, key) && identity_key(setting) != Some(*key))
            .map(str::to_owned)
            .collect();
        let hints_present = !required.is_empty();

        if setting == VPN {
            required.extend(
                flags
                    .iter()
                    .filter(|(key, flag)| key.as_str() != "username" && **flag & NOT_REQUIRED == 0)
                    .map(|(key, _)| key.clone()),
            );

            if required.is_empty() {
                required.push("password".into());
            }
        } else if required.is_empty() {
            let mode = props.get("key-mgmt").and_then(|value| string(value));

            let key = match (setting, mode) {
                (WIFI, Some("wpa-psk" | "sae" | "wpa-none")) => "psk",
                (WIFI, Some("none")) => match props.get("wep-tx-keyidx") {
                    Some(Value::U32(1)) => "wep-key1",
                    Some(Value::U32(2)) => "wep-key2",
                    Some(Value::U32(3)) => "wep-key3",
                    _ => "wep-key0",
                },
                (WIFI, Some("ieee8021x"))
                    if props.get("auth-alg").and_then(|v| string(v)) == Some("leap") =>
                {
                    "leap-password"
                }

                (EAP, _) => "password",
                _ => return None,
            };

            required.push(key.into());
        }

        required.retain(|key| flags.get(key).copied().unwrap_or(0) & NOT_REQUIRED == 0);
        required.sort();
        required.dedup();

        Some(Fields {
            allow_other_vpn_keys: setting == VPN && !hints_present && flags.is_empty(),
            required: required.into_iter().map(Field::new).collect(),
            flags,
        })
    }

    pub fn identity(&self, setting: &str) -> Option<String> {
        let props = self.settings.get(setting)?;

        match setting {
            EAP => Some(
                props
                    .get("identity")
                    .and_then(|value| string(value))
                    .unwrap_or_default()
                    .into(),
            ),
            VPN if props.get("service-type").and_then(|value| string(value))
                == Some(openvpn::SERVICE) =>
            {
                let data = strings(props.get("data")?)?;
                matches!(
                    data.get("connection-type"),
                    Some(&("password" | "password-tls"))
                )
                .then(|| data.get("username").copied().unwrap_or_default().into())
            }

            _ => None,
        }
    }

    pub fn supplied(&self, setting: &str) -> Secrets {
        let Some(props) = self.settings.get(setting) else {
            return Secrets::new();
        };

        if setting == VPN {
            return props
                .get("secrets")
                .and_then(|value| strings(value))
                .unwrap_or_default()
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
        }

        props
            .iter()
            .filter(|(key, _)| supported_key(setting, key))
            .filter_map(|(&key, value)| Some((key.into(), string(value)?.into())))
            .collect()
    }

    pub fn openvpn(&self, setting: &str) -> Option<openvpn::OpenVpn> {
        let props = self.settings.get(setting)?;

        if setting != VPN || string(props.get("service-type")?)? != openvpn::SERVICE {
            return None;
        }

        let entries = |key| {
            props
                .get(key)
                .and_then(|value| strings(value))
                .unwrap_or_default()
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value.into()))
                .collect()
        };

        Some(openvpn::OpenVpn {
            data: entries("data"),
        })
    }

    pub fn saved(&self) -> Vec<(String, String, Secret)> {
        let mut saved = Vec::new();

        for (&setting, props) in &self.settings {
            let Some(fields) = self.request(setting, &[]) else {
                continue;
            };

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
        }

        saved
    }
}

pub(super) fn identity_key(setting: &str) -> Option<&'static str> {
    match setting {
        VPN => Some("username"),
        EAP => Some("identity"),
        _ => None,
    }
}

fn supported_key(setting: &str, key: &str) -> bool {
    match setting {
        VPN => {
            !key.is_empty() && !key.starts_with("x-vpn-") && !key.starts_with("x-dynamic-challenge")
        }
        WIFI => matches!(
            key,
            "psk" | "leap-password" | "wep-key0" | "wep-key1" | "wep-key2" | "wep-key3"
        ),
        EAP => matches!(
            key,
            "password" | "pin" | "private-key-password" | "phase2-private-key-password"
        ),
        _ => false,
    }
}

pub(super) fn string(value: &Value) -> Option<&str> {
    match value {
        Value::String(value) => Some(value),
        _ => None,
    }
}

pub(super) fn strings(value: &Value) -> Option<BTreeMap<&str, &str>> {
    let Value::Array(kind, entries) = value else {
        return None;
    };

    if kind.signature() != "{ss}" {
        return None;
    }

    entries
        .iter()
        .map(|entry| match entry {
            Value::Entry(key, value) => Some((string(key)?, string(value)?)),
            _ => None,
        })
        .collect()
}

pub(super) fn dict(
    key: Type,
    value: Type,
    entries: impl IntoIterator<Item = (Value, Value)>,
) -> Value {
    Value::Array(
        Type::Entry(Box::new(key), Box::new(value)),
        entries
            .into_iter()
            .map(|(key, value)| Value::Entry(Box::new(key), Box::new(value)))
            .collect(),
    )
}

pub(super) fn dict_ss(entries: impl IntoIterator<Item = (String, String)>) -> Value {
    dict(
        Type::Basic('s'),
        Type::Basic('s'),
        entries
            .into_iter()
            .map(|(key, value)| (Value::String(key), Value::String(value))),
    )
}

pub(super) fn reply(setting: String, values: Secrets) -> Vec<Value> {
    let properties = if setting == VPN {
        Value::dict_sv([(
            "secrets".into(),
            dict_ss(
                values
                    .into_iter()
                    .map(|(key, value)| (key, value.into_wire())),
            ),
        )])
    } else {
        Value::dict_sv(
            values
                .into_iter()
                .map(|(key, value)| (key, Value::String(value.into_wire()))),
        )
    };
    vec![dict(
        Type::Basic('s'),
        properties.ty(),
        [(Value::String(setting), properties)],
    )]
}

#[cfg(test)]
mod tests;
