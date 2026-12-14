use super::*;
use crate::fixture_io::Scratch;

fn status(started: i64, minor: i64, major: i64) -> String {
    let mut fields = vec!["0".to_owned(); 22];
    fields[0] = "S".into();
    fields[7] = minor.to_string();
    fields[9] = major.to_string();
    fields[19] = started.to_string();
    format!("42 (worker (with) spaces) {}", fields.join(" "))
}

fn get(fields: &Fields, name: &str) -> Option<i64> {
    fields
        .iter()
        .find(|(key, _)| *key == name)
        .and_then(|(_, value)| *value)
}

#[test]
fn missing_memory_fields_are_unknown_and_zero_is_observed() {
    let stat = status(7, 40, 0);
    let (found, error) = process(
        &stat,
        "Rss: 42 kB\nPss: 30 kB\nPrivate_Clean: 0 kB\nShared_Clean: 3 kB\nShared_Dirty: 4 kB\nSwapPss: 0 kB\n",
        &stat,
    );
    assert!(error.is_none());
    assert_eq!(get(&found, "pss_kib"), Some(30));
    assert_eq!(get(&found, "private_kib"), None);
    assert_eq!(get(&found, "shared_kib"), Some(7));
    assert_eq!(get(&found, "swap_kib"), None);
    assert_eq!(get(&found, "swap_pss_kib"), Some(0));
    assert_eq!(get(&found, "major_faults"), Some(0));
}

#[test]
fn pid_reuse_discards_the_process_read_but_keeps_host_context() {
    let (found, error) = process(
        &status(7, 40, 0),
        "Rss: 42 kB\nPss: 30 kB\n",
        &status(8, 1, 0),
    );
    assert!(found.iter().all(|(_, value)| value.is_none()));
    assert!(error.unwrap().contains("identity changed"));
    let known = host(
        "MemAvailable: 0 kB\nSwapTotal: 10 kB\n",
        "pswpin 0\npswpout 12\n",
        "some avg10=0.01 total=9007199254740993\n",
        "",
    );
    assert_eq!(get(&known, "mem_available_kib"), Some(0));
    assert_eq!(get(&known, "swap_free_kib"), None);
    assert_eq!(get(&known, "swap_in_pages"), Some(0));
    assert_eq!(get(&known, "swap_out_pages"), Some(12));
    assert_eq!(get(&known, "memory_some_us"), Some(9_007_199_254_740_993));
    assert_eq!(get(&known, "memory_full_us"), None);
}

#[test]
fn checkpoint_serializes_integer_timestamps_without_a_float_roundtrip() {
    let scratch = Scratch::new("checkpoint-missing").unwrap();
    let mut sample = read_at(scratch.path(), 42);
    sample.read_start_ns = Some(9_007_199_254_740_993);
    sample.read_end_ns = Some(9_007_199_254_740_995);
    sample.owner_checkpoint = Some(9_007_199_254_740_997);
    let encoded = sample.json();
    assert!(encoded.contains("\"read_start_ns\":9007199254740993"));
    assert!(encoded.contains("\"read_end_ns\":9007199254740995"));
    assert!(encoded.contains("\"owner_checkpoint\":9007199254740997"));
    assert!(encoded.contains("\"rss_kib\":null"));
    assert!(encoded.contains("process stat unavailable"));
    assert!(Json::parse(&encoded).is_ok());
}
