use super::*;

fn stat(started: i64) -> Dict {
    [
        ("started", started),
        ("minor_faults", 40),
        ("major_faults", 0),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.into()))
    .collect()
}

#[test]
fn checkpoints_keep_missing_values_unknown_and_observed_zero_exact() {
    let memory = [
        ("Rss", "42 kB"),
        ("Pss", "30 kB"),
        ("Private_Clean", "0 kB"),
        ("Shared_Clean", "3 kB"),
        ("Shared_Dirty", "4 kB"),
        ("SwapPss", "0 kB"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.into()))
    .collect();
    let identity = stat(7);
    let row = process(Some(&identity), &memory, Some(&identity));
    assert_eq!(row["rss_kib"], Value::Int(42));
    assert!(row["private_kib"].is_null());
    assert_eq!(row["shared_kib"], Value::Int(7));
    assert_eq!(row["swap_pss_kib"], Value::Int(0));
    assert_eq!(row["major_faults"], Value::Int(0));
    assert!(row["swap_kib"].is_null());
}

#[test]
fn reused_pid_invalidates_the_entire_process_checkpoint() {
    let before = stat(7);
    let after = stat(8);
    let memory: Dict = [("Rss".to_owned(), "42 kB".into())].into_iter().collect();
    let row = process(Some(&before), &memory, Some(&after));
    assert!(PROCESS_FIELDS.iter().all(|key| row[*key].is_null()));
    assert!(row["identity_error"].s().contains("identity changed"));
}

#[test]
fn host_pressure_and_swap_keep_missing_counters_and_integer_totals() {
    let rows = Value::Dict(pressure_rows(
        "some avg10=0.01 avg60=0.00 total=9007199254740993\nfull avg10=bad total=0\n",
    ));
    assert_eq!(rows["some"]["total"], Value::Int(9_007_199_254_740_993));
    assert_eq!(rows["full"]["total"], Value::Int(0));
    assert!(rows["full"]["avg10"].is_null());
    let swap = Value::Dict(swap_counters("pswpin 0\npgfault 30\n"));
    assert_eq!(swap["pswpin"], Value::Int(0));
    assert!(swap["pswpout"].is_null());
}

#[test]
fn dump_pair_reports_partial_or_unavailable_without_inventing_a_delta() {
    let mut before = process(None, &Dict::new(), None);
    let missing = dump_pair(before.clone(), before.clone());
    assert_eq!(missing["status"].s(), "unavailable");
    before.set("pid", 42);
    before.set("process_start_ticks", 7);
    before.set("rss_kib", 500);
    let mut after = before.clone();
    after.set("rss_kib", 400);
    let pair = dump_pair(before, after);
    assert_eq!(pair["status"].s(), "partial");
    assert_eq!(pair["after"]["rss_kib"], Value::Int(400));
}

#[test]
fn dump_pair_requires_complete_fields_and_the_same_replying_process() {
    let mut before = obj! { "pid" => 42 };
    for field in PROCESS_FIELDS {
        before.set(field, 0);
    }
    before.set(
        "host",
        obj! {
            "mem_available_kib" => 0, "swap_total_kib" => 0, "swap_free_kib" => 0,
            "swap_in_pages" => 0, "swap_out_pages" => 0,
            "memory_some_us" => 0, "memory_full_us" => 0,
            "io_some_us" => 0, "io_full_us" => 0,
        },
    );
    assert_eq!(
        dump_pair(before.clone(), before.clone())["status"].s(),
        "complete"
    );
    let mut after = before.clone();
    after.set("pid", 43);
    assert_eq!(dump_pair(before.clone(), after)["status"].s(), "partial");
    let mut after = before.clone();
    after.set("process_start_ticks", 1);
    assert_eq!(dump_pair(before, after)["status"].s(), "partial");
}

#[test]
fn lightweight_self_checkpoint_has_an_explicit_read_window() {
    let row = checkpoint(i64::from(std::process::id()));
    assert!(row["identity_error"].is_null());
    assert!(row["pss_kib"].as_i64().is_some_and(|value| value > 0));
    assert!(row["read_end_ns"].as_i128() >= row["read_start_ns"].as_i128());
    assert!(!row.has("threads") && !row.has("memory_mappings") && !row.has("fds"));
}
