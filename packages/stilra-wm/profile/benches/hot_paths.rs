//! Hot paths of `stilra-profile`: the sampler's process reads and the report pipeline.
//! Run with `cargo bench -p stilra-profile --bench hot_paths -- --counters`.

mod fixtures;

use std::rc::Rc;

use stilra_json::{Value, parse};
use stilra_microbench::{Bench, CountingAlloc, black_box};

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut bench = Bench::from_args();

    let process = fixtures::Scratch::new("bench-proc");
    fixtures::process(&process.0, 16);
    bench.run("proc/details-16-threads", || {
        stilra_profile::proc::read::details(&process.0, &stilra_json::Dict::new())
    });

    bench.run("frames/span-lookup", || {
        fixtures::EVENT_NAMES
            .iter()
            .filter(|name| stilra_profile::diag_stats::is_kind(black_box(name)))
            .count()
    });

    let event = Rc::new(Value::Int(1));
    let mut events = stilra_profile::events::Events::default();
    let mut pushed = 0_u32;
    bench.run("base/events-push", || {
        pushed += 1;
        if pushed == 4096 {
            events = stilra_profile::events::Events::default();
            pushed = 0;
        }
        events.push(black_box("surface-commit"), Rc::clone(&event));
    });

    let trace = fixtures::Scratch::new("bench-trace");
    fixtures::capture(&trace.0, 20_000, 1);
    let ticks = Value::Int(100);
    let capture = parse(br#"{"start_mono_ns":1000000000}"#).expect("capture");
    let kinds = std::collections::HashSet::new();
    let merged_path = trace.0.join("merged.out");
    bench.run("trace/merge-20k", || {
        let inputs = stilra_profile::trace::Inputs {
            samples: &[],
            ticks: &ticks,
            capture: &capture,
            analyzer_kinds: &kinds,
        };
        let mut file = std::fs::File::create(&merged_path).expect("target");
        stilra_profile::trace::merge(&trace.0, &mut file, &inputs, None)
            .expect("merge")
            .producers
            .len()
    });

    let samples = fixtures::rows(&fixtures::samples(50));
    let surfaces = Value::List(Vec::new());
    bench.run("memory/summarize-50x8x16", || {
        stilra_profile::memory::summarize(black_box(&samples), &[], &surfaces, &surfaces)
    });

    let report = fixtures::Scratch::new("bench-report");
    fixtures::capture(&report.0, 5_000, 20);
    bench.run("report/full-5k", || {
        stilra_profile::report::report(&report.0, None).expect("report")
    });

    let line = "stilra-wm  1234/1240  [002] 12345.678901:     250000 cpu-clock:ppp: ";
    let frame = "\t    7f1234567890 wl_display_dispatch+0x40 (/usr/lib/libwayland-client.so.0)";
    bench.run("symbols/perf-parse", || {
        (
            stilra_profile::perf::parse::header(black_box(line)).is_some(),
            stilra_profile::perf::parse::frame(black_box(frame)),
        )
    });
}
