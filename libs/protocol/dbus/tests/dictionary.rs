use stilra_dbus::{DictSv, Type, Value};

fn entry(key: Value, value: Value) -> Value {
    Value::Entry(Box::new(key), Box::new(value))
}

#[test]
fn empty_string_variant_dictionary_is_valid() {
    let value = Value::dict_sv([]);
    assert!(value.as_dict_sv().unwrap().is_empty());
    assert!(DictSv::new(&value).unwrap().get("missing").is_none());
}

#[test]
fn dictionary_unwraps_one_variant_and_the_last_duplicate_wins() {
    let value = Value::dict_sv([
        ("key".into(), Value::U32(1)),
        ("other".into(), Value::Bool(true)),
        ("key".into(), Value::String("last".into())),
        (
            "nested".into(),
            Value::dict_sv([("field".into(), Value::I64(7))]),
        ),
        ("wrapped".into(), Value::Variant(Box::new(Value::U32(9)))),
    ]);
    let map = value.as_dict_sv().unwrap();
    assert_eq!(
        map.keys().copied().collect::<Vec<_>>(),
        ["key", "nested", "other", "wrapped"]
    );
    assert_eq!(map["key"], &Value::String("last".into()));
    assert_eq!(map["other"], &Value::Bool(true));
    assert_eq!(map["wrapped"], &Value::Variant(Box::new(Value::U32(9))));
    assert_eq!(map["nested"].as_dict_sv().unwrap()["field"], &Value::I64(7));
    assert!(!map.contains_key("missing"));
    let view = DictSv::new(&value).unwrap();
    for (key, value) in map {
        assert!(std::ptr::eq(view.get(key).unwrap(), value));
    }
    assert!(view.get("missing").is_none());
    let nested = DictSv::new(view.get("nested").unwrap()).unwrap();
    assert_eq!(nested.get("field"), Some(&Value::I64(7)));
}

#[test]
fn dictionary_requires_the_string_variant_array_type() {
    for value in [
        Value::Bool(false),
        Value::Array(Type::Basic('s'), vec![]),
        Value::Array(
            Type::Entry(Box::new(Type::Basic('o')), Box::new(Type::Basic('v'))),
            vec![],
        ),
        Value::Array(
            Type::Entry(Box::new(Type::Basic('s')), Box::new(Type::Basic('s'))),
            vec![],
        ),
        Value::Array(Type::Array(Box::new(Type::Basic('v'))), vec![]),
    ] {
        assert!(DictSv::new(&value).is_none());
        let error = value.as_dict_sv().unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "invalid D-Bus message");
    }
}

#[test]
fn any_malformed_entry_invalidates_the_whole_dictionary() {
    for malformed in [
        Value::Bool(false),
        entry(
            Value::Path("/key".into()),
            Value::Variant(Box::new(Value::U32(1))),
        ),
        entry(Value::String("key".into()), Value::U32(1)),
        entry(Value::String("unrelated".into()), Value::U32(1)),
    ] {
        for index in 0..=2 {
            let mut value =
                Value::dict_sv([("key".into(), Value::U32(1)), ("key".into(), Value::U32(2))]);
            let Value::Array(_, entries) = &mut value else {
                unreachable!()
            };
            entries.insert(index, malformed.clone());
            assert!(DictSv::new(&value).is_none());
            let error = value.as_dict_sv().unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), "invalid D-Bus message");
        }
    }
}
