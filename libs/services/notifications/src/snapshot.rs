use super::{Action, HISTORY_LIMIT, Notification, Notifications, Retention, Seen};
use crate::{Image, strings};
use stilra_dbus::{Type, Value};

fn row_type() -> Type {
    Type::Struct(vec![
        Type::Basic('u'),
        Type::Basic('s'),
        Type::Basic('s'),
        Type::Basic('s'),
        Type::Basic('b'),
        Type::Basic('b'),
        Type::Array(Box::new(Type::Basic('s'))),
        // Zero or one image, already scaled down for display.
        Type::Array(Box::new(Image::wire_type())),
    ])
}

impl Notifications {
    pub(crate) fn snapshot(&self) -> Vec<Value> {
        let rows = self
            .history
            .iter()
            .filter(|item| item.retention == Retention::History)
            .map(|item| {
                let actions: Vec<_> = item
                    .actions
                    .iter()
                    .flat_map(|action| [action.key.as_str(), action.label.as_str()])
                    .collect();
                Value::Struct(vec![
                    Value::U32(item.id),
                    Value::String(item.app.clone()),
                    Value::String(item.summary.clone()),
                    Value::String(item.body.clone()),
                    Value::Bool(item.open),
                    Value::Bool(item.handled()),
                    strings(&actions),
                    Value::Array(
                        Image::wire_type(),
                        item.image.iter().map(Image::wire).collect(),
                    ),
                ])
            })
            .collect();
        vec![Value::Bool(self.dnd), Value::Array(row_type(), rows)]
    }

    pub(crate) fn from_snapshot(body: &[Value]) -> Option<Self> {
        let [Value::Bool(dnd), Value::Array(_, rows)] = body else {
            return None;
        };

        Some(Self {
            available: true,
            dnd: *dnd,
            history: rows
                .iter()
                .take(HISTORY_LIMIT)
                .filter_map(read_row)
                .collect(),
            ..Self::default()
        })
    }
}

fn read_row(row: &Value) -> Option<Notification> {
    let Value::Struct(fields) = row else {
        return None;
    };

    let [
        Value::U32(id),
        Value::String(app),
        Value::String(summary),
        Value::String(body),
        Value::Bool(open),
        Value::Bool(handled),
        Value::Array(_, actions),
        Value::Array(_, images),
    ] = fields.as_slice()
    else {
        return None;
    };
    let actions = actions
        .as_chunks::<2>()
        .0
        .iter()
        .filter_map(|pair| {
            let [Value::String(key), Value::String(label)] = pair else {
                return None;
            };

            Some(Action {
                key: key.clone(),
                label: label.clone(),
            })
        })
        .collect();

    Some(Notification {
        id: *id,
        app: app.clone(),
        summary: summary.clone(),
        body: body.clone(),
        body_spans: Vec::new(),
        open: *open,
        seen: if *handled {
            Seen::Handled
        } else {
            Seen::Unread
        },
        actions,
        icon: String::new(),
        owner: String::new(),
        urgency: 1,
        image: images.first().and_then(Image::parse),
        progress: None,
        sound: None,
        deadline: None,
        lifetime: std::time::Duration::ZERO,
        popup: false,
        resident: false,
        retention: Retention::History,
    })
}
