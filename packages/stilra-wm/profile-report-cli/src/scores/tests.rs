#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::json;

fn capture(other_cpu: f64) -> Value {
    let text = format!(
        r#"{{"gauges":{{
            "all":{{"processes":[
                {{"name":"stilra-wm","pid":1,"rss_kib":204800,"pss_kib":102400,"cpu_percent":5.0}},
                {{"name":"firefox","pid":2,"rss_kib":1,"cpu_percent":{other_cpu}}}]}},
            "idle":{{"processes":[{{"name":"stilra-wm","pid":1,"rss_kib":204800,"wakeups_per_s":10.0}}]}},
            "cache":{{"growth_bytes_per_hour":1048576.0}},
            "client":{{"clients":[{{"surface_id":7,"commits_per_s":30.0}}]}}}},
          "extras":{{"profiler":{{"scanout":{{"direct":3}}}},"memory_snapshot":null}}}}"#
    );
    json::parse(text.as_bytes()).unwrap()
}

#[test]
fn entries_cover_processes_cache_clients_and_profiler() {
    let found = entries(&capture(10.0));
    let keys: Vec<&str> = found.iter().map(|entry| entry.key.as_str()).collect();

    for key in [
        "report:gauges.all.processes.wm.pss_kib",
        "report:gauges.all.processes.other.cpu_percent",
        "report:gauges.idle.processes.wm.wakeups_per_s",
        "report:gauges.cache.growth_bytes_per_hour",
        "report:gauges.client.clients.commits_per_s",
    ] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }

    let pss = found
        .iter()
        .find(|entry| entry.key.ends_with("wm.pss_kib"))
        .unwrap();
    assert_eq!(pss.weight, 4, "wm RAM x4 while RSS exceeds 100 MiB");
    assert!(found.iter().all(|entry| !entry.key.ends_with(".pid")));
    let client = found
        .iter()
        .find(|entry| entry.key.contains("clients"))
        .unwrap();
    assert_eq!(client.label, "surface 7");
}

#[test]
fn a_nix_wrapped_wm_scores_as_wm_with_its_rss_weight() {
    let text = r#"{"gauges":{"all":{"processes":[
        {"name":".stilra-wm-wrap","pid":1,"rss_kib":204800,"pss_kib":102400},
        {"name":".stilra-files-w","pid":2,"rss_kib":1,"pss_kib":1024}]}},
      "extras":{"profiler":{"scanout":{"direct":3}},"memory_snapshot":null}}"#;
    let found = entries(&json::parse(text.as_bytes()).unwrap());
    let pss = found
        .iter()
        .find(|entry| entry.key == "report:gauges.all.processes.wm.pss_kib")
        .expect("wrapped wm row is a wm row");
    assert_eq!(pss.weight, 4, "wm RAM x4 from the wrapped wm RSS");
    assert!(
        found
            .iter()
            .any(|entry| entry.key == "report:gauges.all.processes.other.pss_kib")
    );
}

#[test]
fn markdown_lists_every_entry_and_the_table_is_json() {
    let data = capture(10.0);
    let text = lines(&data).join("\n");
    assert!(text.contains("## Scores"), "{text}");
    assert!(text.contains("firefox (2)"), "{text}");
    let table = table(&[&data], &["a".to_owned()]);
    assert!(json::parse(table.as_bytes()).is_ok(), "{table}");
    assert!(table.contains("report:gauges.all.processes.other.cpu_percent"));
}

#[test]
fn two_captures_rank_by_the_lower_score() {
    let (high, low) = (capture(10.0), capture(2.0));
    let ranked = rows(&[&high, &low]);
    let cpu = ranked
        .iter()
        .find(|row| row.key == "report:gauges.all.processes.other.cpu_percent")
        .unwrap();
    assert_eq!(cpu.scores, vec![Some(20.0), Some(4.0)]);
    assert_eq!(cpu.rank_score(), 4.0);
}

#[test]
fn distinct_library_paths_retain_every_reading() {
    let report=json::parse(br#"{"extras":{"memory_snapshot":{"libraries":[{"path":"/a/lib.so","pss_kib":30},{"path":"/b/lib.so","pss_kib":2}]}}}"#).unwrap();
    let found = rows(&[&report]);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].label, "/a/lib.so");
    assert_eq!(found[1].label, "/b/lib.so");
}

#[test]
fn restarting_processes_preserves_paired_rows_and_display_pids() {
    let first=json::parse(br#"{"gauges":{"all":{"processes":[{"name":"wm","pid":7,"cpu_percent":8},{"name":"app","pid":3,"cpu_percent":2},{"name":"app","pid":2,"cpu_percent":3}]}}}"#).unwrap();
    let second=json::parse(br#"{"gauges":{"all":{"processes":[{"name":"stilra-wm","pid":99,"cpu_percent":10},{"name":"app","pid":12,"cpu_percent":9},{"name":"app","pid":13,"cpu_percent":1}]}}}"#).unwrap();
    let found = rows(&[&first, &second]);
    assert_eq!(found.len(), 3);
    assert!(found.iter().all(|row| row.rank_score() > 0.0));
    assert!(
        found
            .iter()
            .any(|row| row.label.contains("(7)") && row.label.contains("(99)"))
    );
    assert!(found.iter().any(|row| row.values == [Some(3.0), Some(9.0)]));
}

#[test]
fn client_and_route_labels_survive_scoring() {
    let data = crate::obj! {"extras"=>crate::obj!{"memory_snapshot"=>crate::obj!{"client_peaks"=>vec![crate::obj!{"client"=>"editor","peak_bytes"=>2048},crate::obj!{"client"=>"files","peak_bytes"=>1024}]},"profiler"=>crate::obj!{"shm_routes"=>vec![crate::obj!{"step"=>"map","errno"=>5,"count"=>2},crate::obj!{"step"=>"map","errno"=>6,"count"=>3}]}}};
    let ranked = rows(&[&data]);
    assert_eq!(ranked.len(), 4);
    let text = table(&[&data], &["one".into()]);
    assert!(text.contains("editor") && text.contains("files"));
}
