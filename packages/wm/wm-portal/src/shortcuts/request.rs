//! The shortcuts of a BindShortcuts call: `a(sa{sv})` read into requests.
use super::trigger::MAX_FIELD;
use stilra_dbus::Value;

/// One shortcut of a BindShortcuts call.
pub struct Request {
    pub id: String,
    pub description: String,
    /// The app's `preferred_trigger`; empty for none.
    pub preferred_trigger: String,
}

/// `a(sa{sv})` of id and properties; `None` when the shape is wrong.
pub fn parse_requests(shortcuts: &Value) -> Option<Vec<Request>> {
    let Value::Array(_, items) = shortcuts else {
        return None;
    };

    // A verdict is keyed by session and ID. Duplicate IDs would let one
    // trigger's verdict decide a second, different trigger.
    let requests: Vec<_> = items.iter().map(parse_request).collect::<Option<_>>()?;
    let mut ids = std::collections::BTreeSet::new();
    if requests.iter().any(|request| !ids.insert(&request.id)) {
        return None;
    }
    Some(requests)
}

fn parse_request(item: &Value) -> Option<Request> {
    let Value::Struct(fields) = item else {
        return None;
    };

    let [Value::String(id), properties] = fields.as_slice() else {
        return None;
    };

    let properties = properties.as_dict_sv().ok()?;

    let text = |key: &str| match properties.get(key) {
        None => Some(""),
        Some(Value::String(text)) => Some(text.as_str()),
        Some(_) => None,
    };

    let trigger = text("preferred_trigger")?;
    if id.is_empty() || trigger.len() > MAX_FIELD {
        return None;
    }

    Some(Request {
        id: id.clone(),
        description: text("description")?.to_owned(),
        preferred_trigger: trigger.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_oversized_preferred_trigger_before_binding() {
        let item = |length| {
            Value::Struct(vec![
                Value::String("talk".into()),
                Value::dict_sv([(
                    "preferred_trigger".into(),
                    Value::String("a".repeat(length)),
                )]),
            ])
        };
        assert!(parse_request(&item(256)).is_some());
        assert!(parse_request(&item(257)).is_none());
    }
}
