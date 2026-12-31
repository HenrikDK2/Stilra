//! Deterministic synthetic captures shared by the benches and the allocation tests.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use stilra_json::{Value, parse};

/// Compositor event names the trace merge sees, roughly in capture proportions.
pub const EVENT_NAMES: [&str; 12] = [
    "event-handler",
    "surface-commit",
    "compose-damage",
    "pointer-motion",
    "output-frame",
    "surface-applied",
    "surface-buffer",
    "frame-surface",
    "gpu-scene-surface",
    "motion-cpu",
    "surface-full-upload",
    "unmapped-span",
];

/// A private scratch directory, removed on drop.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        let path =
            std::env::temp_dir().join(format!("stilra-profile-{tag}-{}", std::process::id()));
        fs::create_dir_all(&path).expect("scratch directory");
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("cannot remove {}: {error}", self.0.display());
        }
    }
}

/// A compositor producer file with `count` events.
pub fn wm_trace(count: usize) -> String {
    let mut out =
        String::from(r#"{"processId":100,"processStartTicks":5,"droppedEvents":0,"traceEvents":["#);

    for index in 0..count {
        let name = EVENT_NAMES[index % EVENT_NAMES.len()];
        let comma = if index == 0 { "" } else { "," };
        write!(
            out,
            r#"{comma}{{"pid":100,"tid":100,"ts":{}.5,"dur":12.25,"ph":"X","name":"{name}","args":{{"arg0":{},"arg1":{},"arg2":0,"arg3":0}}}}"#,
            1_000_000 + index * 40,
            index % 7,
            index % 3 + 1,
        )
        .expect("string write");
    }

    out.push_str("]}");
    out
}

/// `count` rows of `samples.jsonl`, each with eight processes and their mappings.
pub fn samples(count: usize) -> String {
    let mut out = String::new();

    for sample in 0..count {
        write!(
            out,
            r#"{{"mono_ns":{},"processes":["#,
            1_000_000_000 + sample * 100_000_000
        )
        .expect("string write");

        for process in 0..8 {
            let comma = if process == 0 { "" } else { "," };
            write!(
                out,
                r#"{comma}{{"pid":{},"started":{},"name":"app{process}","pss_kib":{},"utime":{sample},"stime":1,"threads":[],"memory_mappings":["#,
                200 + process,
                10 + process,
                4096 + sample,
            )
            .expect("string write");

            for mapping in 0..16 {
                let comma = if mapping == 0 { "" } else { "," };
                write!(
                    out,
                    r#"{comma}{{"source":"source{}","detail":"/lib/detail{mapping}.so","pools":1,"mapped_kib":{},"rss_kib":64,"pss_kib":{},"swap_kib":0}}"#,
                    mapping % 4,
                    128 + mapping,
                    32 + sample % 5,
                )
                .expect("string write");
            }

            out.push_str("]}");
        }

        out.push_str("]}\n");
    }

    out
}

pub fn rows(jsonl: &str) -> Vec<Value> {
    jsonl
        .lines()
        .map(|line| parse(line.as_bytes()).expect("fixture row"))
        .collect()
}

fn put(path: &Path, text: &str) {
    fs::write(path, text).expect("fixture file");
}

/// A whole capture directory for `report`.
pub fn capture(directory: &Path, events: usize, sample_rows: usize) {
    put(
        &directory.join("capture.json"),
        r#"{"start_mono_ns":1000000000,"duration_ns":10000000000,"clock_ticks":100,"mode":"record"}"#,
    );
    put(&directory.join("samples.jsonl"), &samples(sample_rows));
    put(&directory.join("frames.jsonl"), "");
    put(&directory.join("wm.trace.json"), &wm_trace(events));
}

/// A `/proc/PID` look-alike with `threads` tasks.
pub fn process(directory: &Path, threads: usize) {
    let stat = "100 (stilra-wm) S 1 100 100 0 -1 4194560 500 0 3 0 120 45 0 0 20 0 8 0 9000 \
                1000000 2000 18446744073709551615 1 1 0 0 0 0 0 0 0 0 0 0 17 2 0 0 0 0 0\n";
    let mut status = String::from("Name:\tstilra-wm\n");

    for index in 0..52 {
        writeln!(status, "Field{index}:\t{index} kB").expect("string write");
    }

    status.push_str("voluntary_ctxt_switches:\t1234\nnonvoluntary_ctxt_switches:\t56\n");

    for tid in 100..100 + threads {
        let task = directory.join("task").join(tid.to_string());
        fs::create_dir_all(&task).expect("task directory");
        put(&task.join("stat"), stat);
        put(&task.join("schedstat"), "123456 789 42\n");
        put(&task.join("status"), &status);
    }

    put(
        &directory.join("smaps_rollup"),
        "Rss: 90000 kB\nPss: 70000 kB\nPss_Anon: 40000 kB\nPrivate_Clean: 100 kB\nPrivate_Dirty: 200 kB\n",
    );
    put(
        &directory.join("io"),
        "read_bytes: 4096\nwrite_bytes: 0\nsyscr: 9\nsyscw: 1\n",
    );
    put(&directory.join("status"), &status);
    put(&directory.join("smaps"), "");
}
