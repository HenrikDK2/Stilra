//! One scene's evidence folder: the report and its three images.

use super::png::{png, read_file};
use crate::common::{Result, json::Json};
use std::path::Path;

/// Report bytes, expected image and diff image: compared between the two runs.
pub type Evidence = (Vec<u8>, Vec<u8>, Vec<u8>);

/// Python `repr` of a report value, for the mismatch message.
fn repr(value: &Json) -> String {
    match value {
        Json::Null => "None".into(),
        Json::Bool(true) => "True".into(),
        Json::Bool(false) => "False".into(),
        Json::Num(n) if n.fract() == 0.0 => format!("{}", *n as i64),
        Json::Num(n) => n.to_string(),
        Json::Str(s) => format!("'{s}'"),
        other => other.write(),
    }
}

pub fn evidence(folder: &Path) -> Result<Evidence> {
    let regular = std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir());

    if !regular {
        return Err("missing case directory".into());
    }

    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (width, height) = if name.starts_with("reference-") {
        (101, 73)
    } else {
        (96, 96)
    };
    let report = read_file(&folder.join("report.json"))?;
    let fields = Json::parse(&String::from_utf8_lossy(&report))?;

    if !matches!(fields, Json::Obj(_)) || fields.get("case").as_str() != Some(name.as_str()) {
        return Err("invalid case in report.json".into());
    }

    for (key, expected) in [("width", width), ("height", height), ("changed_pixels", 0)] {
        let got = fields.get(key);
        // `Json` keeps numbers as f64, so `96.0` parses like `96`; Python required an int literal.
        let literal = regex_lite::Regex::new(&format!(r#""{key}"\s*:\s*-?[0-9]+\s*[,}}]"#))
            .expect("static pattern");
        let integral = literal.is_match(&String::from_utf8_lossy(&report))
            && got.as_f64().is_some_and(|n| n.fract() == 0.0);

        if !integral || got.as_f64() != Some(expected as f64) {
            return Err(format!("expected {key}={expected}, received {}", repr(got)));
        }
    }

    if *fields.get("first_mismatch") != Json::Null {
        return Err("report includes a mismatch".into());
    }

    let expected = png(&folder.join("expected.png"), width, height)?;

    if png(&folder.join("actual.png"), width, height)? != expected {
        return Err("expected.png and actual.png differ".into());
    }

    Ok((
        report,
        expected,
        png(&folder.join("diff.png"), width, height)?,
    ))
}
