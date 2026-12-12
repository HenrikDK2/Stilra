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

    pub(crate) fn from_snapshot(body: &mut [Value]) -> Option<Self> {
        let [Value::Bool(dnd), Value::Array(_, rows)] = body else {
            return None;
        };

        Some(Self {
            available: true,
            dnd: *dnd,
            history: rows
                .iter_mut()
                .take(HISTORY_LIMIT)
                .filter_map(read_row)
                .collect(),
            ..Self::default()
        })
    }
}

fn read_row(row: &mut Value) -> Option<Notification> {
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
    ] = fields.as_mut_slice()
    else {
        return None;
    };
    let actions = actions
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .filter_map(|pair| {
            let [Value::String(key), Value::String(label)] = pair else {
                return None;
            };

            Some(Action {
                key: std::mem::take(key),
                label: std::mem::take(label),
            })
        })
        .collect();

    Some(Notification {
        id: *id,
        app: std::mem::take(app),
        summary: std::mem::take(summary),
        body: std::mem::take(body),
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
        image: images.first_mut().and_then(Image::take_snapshot),
        progress: None,
        sound: None,
        deadline: None,
        lifetime: std::time::Duration::ZERO,
        popup: false,
        resident: false,
        retention: Retention::History,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_reuses_tightly_packed_pixels_and_validates_their_layout() {
        for (stride, length) in [(3, 6), (3, 5), (4, 7), (4, 8), (4, 9), (2, 4)] {
            let bytes: Vec<u8> = (0..length).collect();
            let original = bytes.as_ptr();
            let mut row = Value::Struct(vec![
                Value::U32(1),
                Value::String("app".into()),
                Value::String("summary".into()),
                Value::String("body".into()),
                Value::Bool(true),
                Value::Bool(false),
                strings(&[]),
                Value::Array(
                    Image::wire_type(),
                    vec![Value::Struct(vec![
                        Value::I32(1),
                        Value::I32(2),
                        Value::I32(stride),
                        Value::Bool(false),
                        Value::I32(8),
                        Value::I32(3),
                        Value::Bytes(bytes),
                    ])],
                ),
            ]);

            let image = read_row(&mut row).unwrap().image;
            match (stride, length) {
                (3, 6) => {
                    let image = image.unwrap();
                    assert_eq!(image.pixels, [0, 1, 2, 3, 4, 5]);
                    assert_eq!(image.pixels.as_ptr(), original);
                }
                (4, 7 | 8) => assert_eq!(image.unwrap().pixels, [0, 1, 2, 4, 5, 6]),
                _ => assert!(image.is_none()),
            }
        }
    }

    #[test]
    fn padded_rgba_downsampling_preserves_source_coordinates() {
        let mut bytes = Vec::new();
        for y in 0..4 {
            for x in 0..192 {
                bytes.extend_from_slice(&[x, y, 50, 255]);
            }
            bytes.extend_from_slice(&[0; 8]);
        }
        let mut value = Value::Struct(vec![
            Value::I32(192),
            Value::I32(4),
            Value::I32(192 * 4 + 8),
            Value::Bool(true),
            Value::I32(8),
            Value::I32(4),
            Value::Bytes(bytes),
        ]);

        for image in [Image::parse(&value), Image::take_snapshot(&mut value)] {
            let image = image.unwrap();
            assert_eq!((image.width, image.height, image.stride), (96, 2, 384));
            assert_eq!(image.pixels.len(), 768);
            for (index, &pixel) in image.pixels.as_chunks::<4>().0.iter().enumerate() {
                let x = (index % 96) as u8 * 2;
                let y = (index / 96) as u8 * 2;
                assert_eq!(pixel, [x, y, 50, 255]);
            }
        }
    }

    #[test]
    fn history_takes_decoded_text_and_pairs_the_original_actions() {
        let body = String::from("Body text");
        let original = body.as_ptr();
        let mut row = Value::Struct(vec![
            Value::U32(1),
            Value::String("app".into()),
            Value::String("summary".into()),
            Value::String(body),
            Value::Bool(true),
            Value::Bool(false),
            strings(&["first", "Reply", "second", "Later"]),
            Value::Array(Image::wire_type(), vec![]),
        ]);

        let item = read_row(&mut row).unwrap();
        assert_eq!(item.body.as_ptr(), original);
        assert_eq!(item.body, "Body text");
        assert_eq!(item.app, "app");
        assert_eq!(item.summary, "summary");
        let actions = item
            .actions
            .iter()
            .map(|action| (action.key.as_str(), action.label.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(actions, [("first", "Reply"), ("second", "Later")]);
    }
}
