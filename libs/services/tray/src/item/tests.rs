use super::*;
use stilra_dbus::Type;

fn decode(properties: Value) -> Option<Item> {
    Item::decode(42, &Message::bus("GetAll", vec![]).reply(vec![properties]))
}

fn pixmap(side: i32, packed: bool) -> Value {
    let bytes = vec![255; (side * side * 4) as usize];
    Value::Struct(vec![
        Value::I32(side),
        Value::I32(side),
        if packed {
            Value::Bytes(bytes)
        } else {
            Value::Array(
                Type::Basic('y'),
                bytes.into_iter().map(Value::Byte).collect(),
            )
        },
    ])
}

fn pixmaps(images: Vec<Value>) -> Value {
    Value::Array(
        Type::Struct(vec![
            Type::Basic('i'),
            Type::Basic('i'),
            Type::Array(Box::new(Type::Basic('y'))),
        ]),
        images,
    )
}

#[test]
fn packed_pixmap_keeps_argb_byte_order_and_checks_length() {
    let icon = |bytes, budget: &mut usize| {
        pixels(
            &Value::Struct(vec![Value::I32(2), Value::I32(1), Value::Bytes(bytes)]),
            budget,
        )
    };
    let mut budget = MAX_ITEM_PIXMAP_BYTES;
    let mut bytes = vec![255, 1, 2, 3, 127, 4, 5, 6];
    assert_eq!(
        icon(bytes.clone(), &mut budget),
        PixelIcon::argb(2, 1, vec![0xff010203, 0x7f040506])
    );
    assert_eq!(budget, MAX_ITEM_PIXMAP_BYTES - 8);

    let mut tiny = 4;
    assert!(icon(bytes.clone(), &mut tiny).is_none());

    bytes.pop();
    assert!(icon(bytes, &mut budget).is_none());
    assert_eq!(
        bounded(&"a".repeat(MAX_STRING_BYTES + 100)).len(),
        MAX_STRING_BYTES
    );
}

#[test]
fn item_requires_a_return_with_exactly_one_valid_dictionary() {
    for kind in [Kind::Call, Kind::Signal, Kind::Error] {
        let mut reply = Message::bus("GetAll", vec![]).reply(vec![Value::dict_sv([])]);
        reply.kind = kind;
        assert!(Item::decode(42, &reply).is_none());
    }
    for body in [
        vec![],
        vec![Value::Bool(false)],
        vec![Value::dict_sv([]), Value::dict_sv([])],
    ] {
        let reply = Message::bus("GetAll", vec![]).reply(body);
        assert!(Item::decode(42, &reply).is_none());
    }
}

#[test]
fn missing_item_properties_keep_their_defaults() {
    let item = decode(Value::dict_sv([])).unwrap();
    assert_eq!(item.handle, 42);
    assert!(item.id.is_empty() && item.title.is_empty() && item.theme_path.is_empty());
    assert_eq!(item.tooltip, (String::new(), String::new()));
    assert!(item.status == Status::Active);
    assert!(!item.item_is_menu && item.menu.is_none());
    for icon in [item.icon, item.overlay, item.attention] {
        assert!(icon == Icon::default());
    }
}

#[test]
fn duplicate_item_properties_use_the_last_value() {
    let item = decode(Value::dict_sv([
        ("Title".into(), Value::String("first".into())),
        ("Title".into(), Value::String("雪".repeat(1500))),
        ("Status".into(), Value::String("Passive".into())),
        ("Status".into(), Value::String("NeedsAttention".into())),
        ("ItemIsMenu".into(), Value::Bool(false)),
        ("ItemIsMenu".into(), Value::Bool(true)),
        ("Menu".into(), Value::Path("/Menu".into())),
        ("Menu".into(), Value::Path("/NO_DBUSMENU".into())),
        ("IconName".into(), Value::String("first".into())),
        ("IconName".into(), Value::String("last".into())),
    ]))
    .unwrap();
    assert_eq!(item.title.len(), 4095);
    assert!(item.status == Status::NeedsAttention);
    assert!(item.item_is_menu && item.menu.is_none());
    assert_eq!(item.icon.name, "last");
}

#[test]
fn malformed_unrelated_properties_reject_the_whole_item() {
    let mut properties = Value::dict_sv([("Title".into(), Value::String("valid".into()))]);
    let Value::Array(_, entries) = &mut properties else {
        unreachable!()
    };
    entries.push(Value::Entry(
        Box::new(Value::String("unrelated".into())),
        Box::new(Value::Bool(false)),
    ));
    assert!(decode(properties).is_none());
}

#[test]
fn pixmap_slots_share_the_budget_in_icon_overlay_attention_order() {
    let item = decode(Value::dict_sv([
        (
            "IconPixmap".into(),
            pixmaps(vec![pixmap(512, true), pixmap(512, true)]),
        ),
        ("OverlayIconPixmap".into(), pixmaps(vec![pixmap(1, true)])),
        ("AttentionIconPixmap".into(), pixmaps(vec![pixmap(1, true)])),
    ]))
    .unwrap();
    assert_eq!(item.icon.pixmaps.len(), 2);
    assert!(item.overlay.pixmaps.is_empty() && item.attention.pixmaps.is_empty());
    assert!(
        item.icon
            .pixmaps
            .iter()
            .all(|icon| icon.size() == (512, 512))
    );

    let item = decode(Value::dict_sv([
        ("IconPixmap".into(), pixmaps(vec![pixmap(1, false)])),
        ("OverlayIconPixmap".into(), pixmaps(vec![pixmap(1, true)])),
    ]))
    .unwrap();
    assert!(item.icon.pixmaps.is_empty());
    assert_eq!(
        item.overlay.pixmaps,
        vec![PixelIcon::argb(1, 1, vec![0xffffffff]).unwrap()]
    );
}

#[test]
fn pixmap_count_limit_is_applied_before_filtering_invalid_entries() {
    let mut images = vec![Value::Bool(false); 16];
    images.push(pixmap(1, true));
    let item = decode(Value::dict_sv([("IconPixmap".into(), pixmaps(images))])).unwrap();
    assert!(item.icon.pixmaps.is_empty());
    let item = decode(Value::dict_sv([(
        "IconPixmap".into(),
        pixmaps(vec![pixmap(1, true); 17]),
    )]))
    .unwrap();
    assert_eq!(item.icon.pixmaps.len(), 16);
}

#[test]
fn icon_theme_path_preserves_dotted_icon_names() {
    let item = decode(Value::dict_sv([
        ("IconThemePath".into(), Value::String("/tmp/tray".into())),
        ("IconName".into(), Value::String("com.example.App".into())),
    ]))
    .unwrap();
    assert_eq!(
        item.icon.private,
        vec![
            "/tmp/tray/com.example.App.png".to_owned(),
            "/tmp/tray/com.example.App.svg".to_owned(),
        ]
    );
}
