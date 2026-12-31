#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::evidence::testing::document;
use crate::{list, obj};

fn validate(document: &Value) -> Result<(), &'static str> {
    validate_envelope(
        document,
        &Value::from("capture"),
        &Value::from("boot"),
        Value::eq,
    )
}

#[test]
fn accepts_empty_source_and_additive_fields_without_record_validation() {
    let mut document = document();
    assert_eq!(validate(&document), Ok(()));
    document.set("source", "");
    document.set(
        "records",
        list![
            obj! { "kind" => "future-kind", "extra" => true },
            Value::Null
        ],
    );
    assert_eq!(validate(&document), Ok(()));
}

#[test]
fn rejects_non_objects_and_requires_exact_integer_schema() {
    for invalid in [Value::Null, Value::Int(1), Value::from("object"), list![]] {
        assert_eq!(validate(&invalid), Err("expected an evidence object"));
    }
    assert_eq!(validate(&obj! {}), Err("unsupported schema_version"));
    for schema in [
        Value::Null,
        Value::Bool(true),
        Value::Float(1.0),
        Value::Big(1),
        Value::Int(2),
    ] {
        let mut document = document();
        document.set("schema_version", schema);
        document.set("clock_domain", "wrong-clock");
        assert_eq!(validate(&document), Err("unsupported schema_version"));
    }
}

#[test]
fn identity_failures_keep_clock_capture_boot_precedence() {
    let mut document = document();
    for field in ["clock_domain", "capture_id", "boot_id"] {
        document.as_dict_mut().unwrap().remove(field);
    }
    assert_eq!(validate(&document), Err("incompatible clock_domain"));
    document.set("clock_domain", CLOCK_DOMAIN);
    assert_eq!(validate(&document), Err("incompatible capture_id"));
    document.set("capture_id", "capture");
    assert_eq!(validate(&document), Err("incompatible boot_id"));
    document.set("boot_id", "boot");
    assert_eq!(validate(&document), Ok(()));
}

#[test]
fn strict_identity_preserves_falsey_values_and_numeric_representations() {
    for field in ["capture_id", "boot_id"] {
        for (actual, expected, accepted) in [
            (Value::Int(1), Value::Int(1), true),
            (Value::Float(1.0), Value::Float(1.0), true),
            (Value::Float(1.0), Value::Int(1), false),
            (Value::Big(1), Value::Int(1), false),
            (Value::Bool(true), Value::Bool(true), true),
            (Value::Bool(true), Value::Int(1), false),
            (Value::Int(0), Value::Int(0), false),
            (Value::Float(0.0), Value::Float(0.0), false),
            (Value::Null, Value::Null, false),
            (Value::from(""), Value::from(""), false),
        ] {
            let mut document = document();
            document.set(field, actual.clone());
            let mut wanted = document.clone();
            wanted.set(field, expected.clone());
            assert_eq!(
                validate_envelope(
                    &document,
                    &wanted["capture_id"],
                    &wanted["boot_id"],
                    Value::eq
                )
                .is_ok(),
                accepted,
                "{field}: {actual:?} against {expected:?}",
            );
        }
    }
}

#[test]
fn requires_source_coverage_and_records_container_types() {
    for (field, invalid) in [
        ("source", vec![Value::Null, Value::Int(0), obj! {}, list![]]),
        ("coverage", vec![Value::Null, Value::from(""), list![]]),
        ("records", vec![Value::Null, Value::from(""), obj! {}]),
    ] {
        let mut missing = document();
        missing.as_dict_mut().unwrap().remove(field);
        assert_eq!(validate(&missing), Err("invalid evidence envelope"));
        for value in invalid {
            let mut document = document();
            document.set(field, value);
            assert_eq!(validate(&document), Err("invalid evidence envelope"));
        }
    }
}
