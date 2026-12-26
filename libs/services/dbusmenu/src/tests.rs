use super::*;
use stilra_image_api::Image;
use stilra_image_encode::Png;

fn row(properties: Value) -> Value {
    Value::Variant(Box::new(Value::Struct(vec![
        Value::I32(1),
        properties,
        Value::Array(Type::Basic('v'), vec![]),
    ])))
}

fn png(side: usize) -> Vec<u8> {
    Png::encode(&Image {
        width: side,
        height: side,
        pixels: vec![0xff00ff00; side * side],
    })
    .unwrap()
}

#[test]
fn page_text_and_decoded_icons_are_bounded_together() {
    let row = row(Value::dict_sv([
        ("icon-data".into(), Value::Bytes(png(256))),
        ("label".into(), Value::String("雪".repeat(300))),
        ("icon-name".into(), Value::String("x".repeat(256))),
    ]));
    let rows = page_rows(&vec![row; 6]);
    assert_eq!(rows.len(), 6);
    let bytes: usize = rows
        .iter()
        .filter_map(|row| row.icon_data.as_ref())
        .map(|icon| {
            let (width, height) = icon.size();
            width * height * 4
        })
        .sum();
    assert_eq!(bytes, 1 << 20);
    assert!(
        rows.iter()
            .all(|row| row.label.len() == 510 && row.icon_name.is_empty())
    );
    assert!(rows.last().unwrap().enabled);
}

#[test]
fn missing_row_properties_keep_their_defaults_and_page_limit() {
    let value = row(Value::dict_sv([]));
    let mut remaining = PAGE_ART;
    assert_eq!(
        Row::decode(&value, &mut remaining).unwrap(),
        Row {
            id: 1,
            label: String::new(),
            enabled: true,
            separator: false,
            submenu: false,
            toggle: None,
            icon_name: String::new(),
            icon_data: None,
        }
    );
    assert_eq!(remaining, PAGE_ART);
    assert_eq!(page_rows(&vec![value; PAGE_ROWS + 1]).len(), PAGE_ROWS);
}

#[test]
fn row_body_shape_and_malformed_unrelated_properties_are_rejected() {
    let mut remaining = PAGE_ART;
    for value in [
        Value::Bool(false),
        Value::Variant(Box::new(Value::Bool(false))),
        Value::Variant(Box::new(Value::Struct(vec![]))),
    ] {
        assert!(Row::decode(&value, &mut remaining).is_none());
    }
    let mut properties = Value::dict_sv([("icon-data".into(), Value::Bytes(png(1)))]);
    let Value::Array(_, entries) = &mut properties else {
        unreachable!()
    };
    entries.push(Value::Entry(
        Box::new(Value::String("unrelated".into())),
        Box::new(Value::Bool(false)),
    ));
    assert!(Row::decode(&row(properties), &mut remaining).is_none());
    assert_eq!(remaining, PAGE_ART);
}

#[test]
fn duplicate_row_properties_use_the_last_value() {
    let mut remaining = PAGE_ART;
    let value = row(Value::dict_sv([
        ("visible".into(), Value::Bool(false)),
        ("visible".into(), Value::Bool(true)),
        ("enabled".into(), Value::Bool(true)),
        ("enabled".into(), Value::Bool(false)),
        ("label".into(), Value::String("first".into())),
        ("label".into(), Value::String("last".into())),
        ("toggle-type".into(), Value::String("checkmark".into())),
        ("toggle-type".into(), Value::String("radio".into())),
        ("toggle-state".into(), Value::I32(0)),
        ("toggle-state".into(), Value::I32(1)),
    ]));
    let decoded = Row::decode(&value, &mut remaining).unwrap();
    assert_eq!(decoded.label, "last");
    assert!(!decoded.enabled);
    assert_eq!(decoded.toggle, Some(Toggle::Radio(1)));
    let hidden = row(Value::dict_sv([("visible".into(), Value::Bool(false))]));
    assert!(Row::decode(&hidden, &mut remaining).is_none());
}

#[test]
fn packed_and_unpacked_icon_data_keep_the_same_pixels_and_budget() {
    let bytes = png(1);
    let mut unpacked: Vec<_> = bytes.iter().copied().map(Value::Byte).collect();
    unpacked.insert(1, Value::Bool(false));
    for data in [
        Value::Bytes(bytes),
        Value::Array(Type::Basic('y'), unpacked),
    ] {
        let mut remaining = PAGE_ART;
        let value = row(Value::dict_sv([("icon-data".into(), data)]));
        let decoded = Row::decode(&value, &mut remaining).unwrap();
        assert_eq!(
            decoded.icon_data,
            stilra_icons_pixels::PixelIcon::argb(1, 1, vec![0xff00ff00])
        );
        assert_eq!(remaining, PAGE_ART - 4);
        for mut remaining in [0, 3] {
            let before = remaining;
            assert!(
                Row::decode(&value, &mut remaining)
                    .unwrap()
                    .icon_data
                    .is_none()
            );
            assert_eq!(remaining, before);
        }
    }
}

#[test]
fn oversized_encoded_icons_do_not_spend_the_page_budget() {
    let mut bytes = png(1);
    bytes.resize(256 * 1024 + 1, 0);
    for data in [
        Value::Bytes(bytes.clone()),
        Value::Array(
            Type::Basic('y'),
            bytes.into_iter().map(Value::Byte).collect(),
        ),
    ] {
        let mut remaining = PAGE_ART;
        let value = row(Value::dict_sv([("icon-data".into(), data)]));
        assert!(
            Row::decode(&value, &mut remaining)
                .unwrap()
                .icon_data
                .is_none()
        );
        assert_eq!(remaining, PAGE_ART);
    }
}
