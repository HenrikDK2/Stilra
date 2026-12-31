use crate::json::{self, Value};
use crate::{list, obj};
use std::path::Path;
use stilra_os_files::file_tree::Stage;

pub fn directory() -> Stage {
    Stage::with_prefix(&std::env::temp_dir(), ".profile-evidence-").expect("test fixture")
}

pub fn document() -> Value {
    obj! {
        "schema_version" => 1, "clock_domain" => "linux-clock-monotonic",
        "capture_id" => "capture", "boot_id" => "boot", "source" => "fixture",
        "coverage" => obj! {}, "records" => list![obj! { "kind" => "future-kind" }],
        "future_field" => true,
    }
}

pub fn write(path: &Path, document: &Value) {
    std::fs::write(path, json::dumps(document, json::Style::Compact)).expect("test fixture");
}
