#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;
use crate::json::Value;
use crate::obj;

fn thread(tid: i64, switches: i64) -> Value {
    obj! { "tid" => tid, "voluntary" => switches, "involuntary" => 0 }
}

fn process(name: &str, step: i64) -> Value {
    obj! {
        "pid" => 7, "started" => 1, "name" => name,
        "utime" => 10 * step, "stime" => 0, "minor_faults" => 100 * step, "major_faults" => step,
        "rss_kib" => 1000 + 60 * step, "pss_kib" => 2048,
        "threads" => vec![thread(7, 50 * step)],
        "io_bytes" => obj! { "write_bytes" => 1_048_576 * step, "syscw" => 20 * step },
    }
}

/// Samples at 0, 10 and 20 s.
fn samples() -> Vec<Value> {
    (0..3)
        .map(|step| {
            obj! {
                "mono_ns" => step * 10_000_000_000_i64,
                "processes" => vec![process("stilra-wm", step)],
                "system" => obj! { "cache_bytes" => 1000 + 500 * step },
            }
        })
        .collect()
}

#[test]
fn process_gauges_derive_rates_slope_and_disk_from_samples() {
    let report = summarize(
        &samples(),
        &Value::Int(100),
        &[],
        &Value::Null,
        &Value::Null,
    );
    let row = &report["all"]["processes"][0];
    assert_eq!(row["cpu_percent"].f(), 1.0);
    assert_eq!(row["wakeups_per_s"].f(), 5.0);
    assert_eq!(row["rss_slope_kib_per_min"].f(), 360.0);
    assert_eq!(row["minor_faults_per_s"].f(), 10.0);
    assert_eq!(row["major_faults_per_s"].f(), 0.1);
    assert_eq!(row["write_bytes_per_hour"].f(), 377_487_360.0);
    assert_eq!(row["write_syscalls_per_s"].f(), 2.0);
    assert!(row["fsync_count"].is_null());
    assert!(row["score"].f() > 1.0);
    assert_eq!(report["all"]["wm_wakeups_per_s"].f(), 5.0);
}

#[test]
fn cache_growth_per_hour_uses_first_and_last_readings() {
    let report = summarize(
        &samples(),
        &Value::Int(100),
        &[],
        &Value::Null,
        &Value::Null,
    );
    assert_eq!(report["cache"]["growth_bytes"].i(), 1000);
    assert_eq!(report["cache"]["growth_bytes_per_hour"].f(), 180_000.0);
    assert!(
        !summarize(&[], &Value::Int(100), &[], &Value::Null, &Value::Null)["cache"]["available"]
            .truthy()
    );
}

#[test]
fn idle_gauges_cover_only_the_longest_idle_period_and_name_the_sources() {
    let idle = obj! { "periods" => vec![
        obj! { "start_ns" => 0, "end_ns" => 1_000_000_000_i64 },
        obj! { "start_ns" => 10_000_000_000_i64, "end_ns" => 20_000_000_000_i64 },
    ]};
    let budget = obj! { "wakeups" => vec![obj! {
        "component" => "wm", "pid" => 7,
        "sources" => vec![obj! { "name" => "frame-timer", "per_s" => 4.5 }],
        "timer_sites" => vec![obj! { "arms" => 3 }, obj! { "arms" => 4 }],
    }]};
    let report = summarize(&samples(), &Value::Int(100), &[], &idle, &budget);
    let quiet = &report["idle"];
    assert_eq!(quiet["window_s"].f(), 10.0);
    assert_eq!(quiet["wm_wakeups_per_s"].f(), 5.0);
    assert_eq!(quiet["sources"][0]["timer_arms"].i(), 7);
    assert!(markdown(&report).join("\n").contains("frame-timer 4.5/s"));
    let none = summarize(
        &samples(),
        &Value::Int(100),
        &[],
        &Value::Null,
        &Value::Null,
    );
    assert!(!none["idle"]["available"].truthy());
}

#[test]
fn a_pid_reuse_or_counter_reset_is_never_a_negative_rate() {
    let mut rows = samples();
    rows.remove(0);
    rows[1].set(
        "processes",
        vec![obj! {
            "pid" => 7, "started" => 1, "name" => "stilra-wm", "utime" => 0, "stime" => 0,
            "threads" => vec![thread(7, 1)], "io_bytes" => obj! { "write_bytes" => 0 },
        }],
    );
    let report = summarize(&rows, &Value::Int(100), &[], &Value::Null, &Value::Null);
    let row = &report["all"]["processes"][0];
    assert!(row["cpu_percent"].is_null());
    assert!(row["wakeups_per_s"].is_null());
    assert!(row["write_bytes_per_hour"].is_null());
}

fn frame(ns: i64, commit: i64, direct: Option<bool>, copies: Option<i64>) -> Value {
    let mut surface = obj! { "surface_id" => 4, "commit_sequence" => commit };
    if let Some(direct) = direct {
        surface.set("direct_scanout", direct);
    }
    if let Some(copies) = copies {
        surface.set("copies", copies);
    }
    obj! { "frame_ns" => ns, "duration_ns" => 1000, "surfaces" => vec![surface] }
}

#[test]
fn client_gauges_report_rates_hits_and_copies_or_say_unobserved() {
    let frames = [
        frame(0, 1, Some(true), Some(0)),
        frame(500_000_000, 2, Some(false), Some(2)),
        frame(1_000_000_000, 3, Some(true), Some(1)),
    ];
    let client = client::summarize(&frames);
    assert_eq!(client["composed_frames_per_s"].f(), 2.0);
    assert_eq!(client["clients"][0]["commits_per_s"].f(), 2.0);
    assert_eq!(client["direct_scanout_hit_rate"].f(), 0.6667);
    assert_eq!(client["extra_copies_per_frame"].f(), 1.0);
    let bare = client::summarize(&[frame(0, 1, None, None), frame(1_000_000_000, 2, None, None)]);
    assert!(bare["direct_scanout_hit_rate"].is_null());
    assert!(bare["extra_copies_per_frame"].is_null());
    assert!(!client::summarize(&[])["available"].truthy());
}

#[test]
fn cache_growth_uses_two_reads_over_a_minute_of_recording() {
    use crate::proc::cache::Sample;
    let mut reads = 0;
    let rows: Vec<_> = (0..=30)
        .map(|point| {
            let kind = if point == 0 || point == 30 {
                Sample::Boundary
            } else {
                Sample::Interval
            };
            let size = kind.bytes(|| {
                reads += 1;
                Some(100 + point)
            });
            obj! {"mono_ns"=>point*2_000_000_000_u64,"system"=>obj!{"cache_bytes"=>size}}
        })
        .collect();
    assert_eq!(reads, 2);
    assert_eq!(rows[1]["system"]["cache_bytes"], Value::Null);
    let report = cache(&rows);
    assert_eq!(report["bytes"].i(), 130);
    assert_eq!(report["growth_bytes"].i(), 30);
    assert_eq!(report["growth_bytes_per_hour"].f(), 1800.);
}

#[test]
fn mirrored_frames_and_direct_scanout() {
    let mut frames = vec![];
    for at in [0, 500000000, 1000000000] {
        for output in ["left", "right"] {
            let mut row = frame(at, at, None, None);
            row.set("output", output);
            row.set("direct_scanout", output == "right");
            frames.push(row);
        }
    }

    let gauge = client::summarize(&frames);
    assert_eq!(gauge["composed_frames_per_s"].f(), 2.);
    assert_eq!(gauge["direct_scanout_hit_rate"].f(), 0.5);
}
#[test]
fn reused_thread_and_interior_reset_are_unknown() {
    let rows:Vec<_>=[(1,10),(1,3),(2,30)].into_iter().map(|(started,count)|obj!{"utime"=>count,"stime"=>0,"threads"=>vec![obj!{"tid"=>2,"started"=>started,"voluntary"=>count,"involuntary"=>0}]}).collect();
    let points: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| series::Point {
            ns: i as i64 * 1000000000,
            row,
        })
        .collect();
    let row = process::gauge((7, 1), &points, 100.).unwrap();
    assert!(row["cpu_percent"].is_null() && row["wakeups_per_s"].is_null());
}
