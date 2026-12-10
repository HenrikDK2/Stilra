//! Report sections built from per-surface evidence on the costly-client rows (surface_report.py).
//!
//! Gate bit names mirror `gate` in `packages/wm/wm/src/state/lazy.rs`.

mod markdown;

use crate::json::{Dict, Value};
use crate::py;

pub use markdown::markdown;

pub(crate) const GATE_BITS: &[&str] = &[
    "no-gpu",
    "size",
    "alpha",
    "buffer-ten-bit",
    "hidden",
    "ten-bit",
    "pixels-lost",
    "captured",
    "resample",
    "solid",
    "color",
    "hdr",
    "held",
    "dmabuf",
    "native-scaled",
    "effects",
    "banner",
    "capture-blocks",
    "texture",
    "diff",
    "corners",
];

pub const EVENTS: &[&str] = &[
    "surface-lazy-gate",
    "surface-buffer-viewport",
    "surface-viewport-fallback",
    "surface-upload-path",
    "surface-oversized",
];

fn fallback(reason: i128) -> String {
    match reason {
        1 => "geometry changed this commit".into(),
        2 => "buffer size unknown".into(),
        3 => "geometry does not fit the buffer".into(),
        _ => format!("reason {reason}"),
    }
}

fn int(value: &Value) -> i128 {
    value.as_i128().unwrap_or(0)
}

/// Python `Counter` with first-touch key order.
#[derive(Default, Debug)]
pub struct Counter<K> {
    pub entries: Vec<(K, i128)>,
}

impl<K: PartialEq> Counter<K> {
    pub fn add(&mut self, key: K, amount: i128) {
        match self.entries.iter_mut().find(|(name, _)| *name == key) {
            Some((_, total)) => *total += amount,
            None => self.entries.push((key, amount)),
        }
    }

    pub fn get(&self, key: &K) -> i128 {
        self.entries
            .iter()
            .find(|(name, _)| name == key)
            .map_or(0, |(_, total)| *total)
    }
}

/// The per-surface builder state of `blank()`.
#[derive(Default, Debug)]
pub struct Blank {
    pub upload: Counter<&'static str>,
    gate_bits: Vec<u32>,
    gate_mask: Option<Value>,
    gate_since: Option<f64>,
    gate_dwell_us: Vec<(Option<u32>, f64)>,
    viewport: Value,
    viewport_fallback: Counter<i128>,
    oversized: Value,
}

pub fn upload(total: &mut Counter<&'static str>, args: &Value) {
    total.add("bytes", int(&args["arg1"]));
    total.add("rects", int(&args["arg2"]));
    total.add("pool_hits", int(&args["arg3"]) >> 32);
    total.add("pool_misses", int(&args["arg3"]) & 0xFFFF_FFFF);
}

fn bits(mask: i128) -> impl Iterator<Item = u32> {
    (0..32).filter(move |bit| mask >> bit & 1 == 1)
}

/// Charge the time since the last gate change to its state: `lazy` (mask 0) and each set bit.
fn dwell(row: &mut Blank, until_us: f64) {
    let (Some(since), Some(mask)) = (row.gate_since, &row.gate_mask) else {
        return;
    };

    let elapsed = (until_us - since).max(0.0);
    let mask = int(mask);

    let keys: Vec<Option<u32>> = if mask == 0 {
        vec![None]
    } else {
        bits(mask).map(Some).collect()
    };

    for key in keys {
        match row.gate_dwell_us.iter_mut().find(|(name, _)| *name == key) {
            Some((_, total)) => *total += elapsed,
            None => row.gate_dwell_us.push((key, elapsed)),
        }
    }

    row.gate_since = Some(until_us);
}

pub fn observe(row: &mut Blank, name: &str, args: &Value, ts_us: f64) {
    match name {
        "surface-lazy-gate" => {
            dwell(row, ts_us);
            let mask = &args["arg1"];
            row.gate_since = Some(ts_us);
            row.gate_mask = Some(mask.clone());

            for bit in bits(int(mask)) {
                if !row.gate_bits.contains(&bit) {
                    row.gate_bits.push(bit);
                }
            }
        }
        "surface-buffer-viewport" => {
            let mut view = Dict::new();
            view.insert("surface_pixels", &args["arg1"]);
            view.insert("x", int(&args["arg2"]) >> 32);
            view.insert("y", int(&args["arg2"]) & 0xFFFF_FFFF);
            view.insert("width", int(&args["arg3"]) >> 32);
            view.insert("height", int(&args["arg3"]) & 0xFFFF_FFFF);
            row.viewport = Value::Dict(view);
        }
        "surface-upload-path" => {
            row.upload.add("staged_bytes", int(&args["arg1"]));
            row.upload.add("pinned_bytes", int(&args["arg2"]));
        }
        "surface-viewport-fallback" => row.viewport_fallback.add(int(&args["arg1"]), 1),
        _ => {
            row.oversized = crate::obj! {
                "width" => &args["arg1"],
                "height" => &args["arg2"],
                "limit" => &args["arg3"],
            };
        }
    }
}

/// Close the open gate interval at `end_us` (capture end); the report keys in `blank()` order.
pub fn evidence(row: &mut Blank, end_us: f64) -> Dict {
    dwell(row, end_us);
    let mut out = Dict::new();
    out.insert(
        "upload",
        row.upload
            .entries
            .iter()
            .map(|(key, total)| ((*key).to_owned(), Value::from(*total)))
            .collect::<Dict>(),
    );
    out.insert(
        "gate_bits",
        row.gate_bits
            .iter()
            .map(|bit| (bit.to_string(), Value::Int(1)))
            .collect::<Dict>(),
    );
    out.insert("gate_mask", row.gate_mask.clone());
    out.insert("viewport", row.viewport.clone());
    let fallbacks = row
        .viewport_fallback
        .entries
        .iter()
        .map(|(reason, count)| (fallback(*reason), Value::from(*count)));
    out.insert("viewport_fallback", fallbacks.collect::<Dict>());
    out.insert("oversized", row.oversized.clone());
    let dwell_ms = row.gate_dwell_us.iter().map(|(key, value)| {
        let name = key.map_or_else(|| "lazy".to_owned(), |bit| bit_name(&bit.to_string()));
        (name, Value::Float(py::round(value / 1000.0, 3)))
    });
    out.insert("gate_dwell_ms", dwell_ms.collect::<Dict>());

    out
}

/// A gate bit's name; report.json round-trips the bit keys as strings.
fn bit_name(bit: &str) -> String {
    match bit.parse::<usize>() {
        Ok(index) if index < GATE_BITS.len() => GATE_BITS[index].to_owned(),
        _ => format!("bit{bit}"),
    }
}
