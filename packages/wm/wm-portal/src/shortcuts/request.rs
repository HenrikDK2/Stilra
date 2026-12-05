//! The shortcuts of a BindShortcuts call: `a(sa{sv})` read into requests.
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

    items.iter().map(parse_request).collect()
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
        None => Some(String::new()),
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => None,
    };

    if id.is_empty() {
        return None;
    }

    Some(Request {
        id: id.clone(),
        description: text("description")?,
        preferred_trigger: text("preferred_trigger")?,
    })
}
