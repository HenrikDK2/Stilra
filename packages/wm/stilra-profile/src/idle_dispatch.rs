//! Idle budget: thread-CPU time per dispatch of each wakeup source (idle_dispatch.py).
//!
//! Reads the `dispatches`, `no_work_dispatches` and `cpu_*_ns` members of a `*.wakeups.json`
//! source (`libs/platform/sys/src/event/dispatch_cpu.rs`). A dispatch has no work when it added
//! no damage and reported none through `event::note_work`.

use crate::json::{Dict, Value};
use crate::py::{round, str_of};

const PERCENTILES: [&str; 5] = ["p50", "p90", "p99", "p999", "max"];

/// CPU per dispatch of one wakeup source (µs), or `None` for files that predate it.
pub fn summarize(source: &Value) -> Value {
    if !source.has("cpu_ns") {
        return Value::Null;
    }

    let count = &source["dispatches"];
    let cpu = source["cpu_ns"].f();
    let mut cost = Dict::new();
    cost.insert("dispatches", count.clone());
    cost.insert("no_work", source["no_work_dispatches"].clone());
    cost.insert("cpu_ms", round(cpu / 1e6, 3));
    cost.insert(
        "mean_us",
        if count.truthy() {
            Value::Float(round(cpu / count.f() / 1e3, 2))
        } else {
            Value::Int(0)
        },
    );

    for name in PERCENTILES {
        cost.insert(
            format!("{name}_us"),
            round(source[format!("cpu_{name}_ns").as_str()].f() / 1e3, 2),
        );
    }

    Value::Dict(cost)
}

/// Report lines for [`summarize`] output; empty when the source never ran a handler.
pub fn markdown(cost: &Value) -> Vec<String> {
    if !cost.truthy() || !cost["dispatches"].truthy() {
        return Vec::new();
    }

    let field = |name: &str| str_of(&cost[name]);

    vec![format!(
        "    - CPU per dispatch: {} ms over {} (mean {} µs, p50 {}, p90 {}, p99 {}, p99.9 {}, \
         max {} µs); {} without recorded damage or work marker",
        field("cpu_ms"),
        field("dispatches"),
        field("mean_us"),
        field("p50_us"),
        field("p90_us"),
        field("p99_us"),
        field("p999_us"),
        field("max_us"),
        field("no_work"),
    )]
}
