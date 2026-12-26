//! Parsing and writing profile-sized JSON. Run side by side with `just bench stilra-json`; the
//! `style` pair needs no base build (`just bench stilra-json style --head-only --counters`).

use stilra_json::{Style, dumps, parse};
use stilra_microbench::{Bench, CountingAlloc, black_box};

/// Lets `--counters` count allocations.
#[global_allocator]
static ALLOCATOR: CountingAlloc = CountingAlloc;

/// `count` objects like the profiler's event records: strings, integers, floats, a list.
fn document(count: usize) -> String {
    let rows: Vec<String> = (0..count)
        .map(|index| {
            format!(
                r#"{{"name":"client-commit","pid":{},"ts":{},"dur":{:.3},"args":{{"surface":{},"app_id":"org.stilra.files","damage":[0,0,{},{}]}}}}"#,
                1000 + index % 7,
                1_700_000_000_000u64 + index as u64 * 8333,
                index as f64 * 0.37,
                index % 64,
                640 + index % 9,
                480 + index % 5,
            )
        })
        .collect();

    format!(r#"{{"schema_version":1,"events":[{}]}}"#, rows.join(","))
}

fn main() {
    let mut bench = Bench::from_args();

    let unique = (0..5000)
        .map(|i| format!(r#"{{"path/{i}":1}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let cold = format!(r#"{{"events":[{unique},{}]}}"#, document(100));
    bench.run("parse/path-churn", || {
        parse(black_box(cold.as_bytes())).unwrap()
    });
    for count in [100, 10_000] {
        let text = document(count);
        bench.run(&format!("parse/events{count}"), || {
            parse(black_box(text.as_bytes())).unwrap()
        });
        bench.run(&format!("lazy/events{count}"), || {
            let bytes = black_box(text.as_bytes());
            let (_, ranges) = stilra_json::parse_split(bytes, "events").unwrap();
            for range in ranges.unwrap() {
                black_box(stilra_json::parse_range(bytes, range).unwrap());
            }
        });
        let value = parse(text.as_bytes()).unwrap();
        bench.run(&format!("dumps/events{count}"), || {
            dumps(black_box(&value), Style::Compact)
        });
        bench.run_pair(
            &format!("style/events{count}"),
            || dumps(black_box(&value), Style::Indent),
            || dumps(black_box(&value), Style::Compact),
        );
    }
}
