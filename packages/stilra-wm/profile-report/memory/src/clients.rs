//! Peak surface memory per client type (the app id, else the executable name): the highest
//! sum of its surfaces' bytes in any one `memory:Sample` window of the capture.
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

/// One surface gauge observed in sample window `sample`.
pub struct Reading {
    pub sample: u64,
    pub surface: u64,
    pub bytes: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Peak {
    pub client: String,
    pub peak_bytes: u64,
    /// Distinct surfaces of the type that held memory in the peak window.
    pub surfaces: usize,
}

/// Peaks per type, largest first. `types` maps surface id to its client type; a surface with
/// no entry counts as `unknown`.
pub fn peaks(readings: &[Reading], types: &BTreeMap<u64, String>) -> Vec<Peak> {
    let mut windows: BTreeMap<(u64, &str), (u64, BTreeSet<u64>)> = BTreeMap::new();

    for reading in readings.iter().filter(|reading| reading.bytes != 0) {
        let client = types
            .get(&reading.surface)
            .map_or("unknown", String::as_str);
        let entry = windows.entry((reading.sample, client)).or_default();

        entry.0 += reading.bytes;

        entry.1.insert(reading.surface);
    }

    let mut best: BTreeMap<&str, (u64, usize)> = BTreeMap::new();

    for ((_, client), (bytes, surfaces)) in &windows {
        let entry = best.entry(client).or_default();

        if *bytes > entry.0 {
            *entry = (*bytes, surfaces.len());
        }
    }

    let mut peaks: Vec<Peak> = best
        .into_iter()
        .map(|(client, (peak_bytes, surfaces))| Peak {
            client: client.to_owned(),
            peak_bytes,
            surfaces,
        })
        .collect();

    // perf-ok: stable order matters (ties keep the name order)
    peaks.sort_by_key(|peak| std::cmp::Reverse(peak.peak_bytes));
    peaks
}

/// `"client_peaks":[{"client":…,"peak_bytes":…,"surfaces":…}…]`
pub fn write(out: &mut impl Write, peaks: &[Peak]) -> io::Result<()> {
    out.write_all(br#""client_peaks":["#)?;

    for (index, peak) in peaks.iter().enumerate() {
        if index != 0 {
            out.write_all(b",")?;
        }

        out.write_all(br#"{"client":"#)?;
        stilra_trace::profile::json_string(out, &peak.client)?;
        write!(
            out,
            r#","peak_bytes":{},"surfaces":{}}}"#,
            peak.peak_bytes, peak.surfaces
        )?;
    }

    out.write_all(b"]")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    fn reading(sample: u64, surface: u64, bytes: u64) -> Reading {
        Reading {
            sample,
            surface,
            bytes,
        }
    }

    #[test]
    fn the_peak_is_the_highest_window_sum_per_type() {
        let types = BTreeMap::from([
            (1, "firefox".to_owned()),
            (2, "firefox".to_owned()),
            (3, "foot".to_owned()),
        ]);
        let readings = [
            reading(0, 1, 100),
            reading(0, 2, 50),
            reading(0, 3, 400),
            reading(1, 1, 300),
            reading(1, 2, 10),
            reading(1, 3, 0),
            reading(1, 9, 7),
        ];
        let peaks = peaks(&readings, &types);

        assert_eq!(
            peaks,
            [
                Peak {
                    client: "foot".into(),
                    peak_bytes: 400,
                    surfaces: 1
                },
                Peak {
                    client: "firefox".into(),
                    peak_bytes: 310,
                    surfaces: 2
                },
                Peak {
                    client: "unknown".into(),
                    peak_bytes: 7,
                    surfaces: 1
                },
            ]
        );

        let mut out = Vec::new();
        write(&mut out, &peaks[..1]).unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            r#""client_peaks":[{"client":"foot","peak_bytes":400,"surfaces":1}]"#
        );
    }
}
