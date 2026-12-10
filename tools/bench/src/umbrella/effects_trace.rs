//! Compose and blur samples extracted from a finished session trace.

use super::effects::MODE_ANIMATE;

#[derive(Default)]
pub struct TraceSamples {
    pub compose_ns: Vec<i64>,
    pub blur_ms: Vec<f64>,
    pub blur_events: usize,
    pub cold_compose_ns: Option<i64>,
    pub prewarm_ns: Option<i64>,
    pub idle_compose_ns: Vec<f64>,
    pub blur_cache_bytes: Vec<i64>,
}

/// Pick the qualifying compose frames out of the trace; vulkan frames count to the fence.
pub fn collect_samples(
    events: &[Vec<String>],
    mode: &str,
    ranking: bool,
    vulkan: bool,
) -> TraceSamples {
    let mut samples = TraceSamples::default();
    let (mut blurred, mut mapped) = (false, false);
    let blur_event = if vulkan { "gpu-blur" } else { "blur" };

    let compose_event = if vulkan {
        "gpu-compose-ns"
    } else {
        "compose-ns"
    };

    for row in events {
        let [event, value, ..] = row.as_slice() else {
            continue;
        };

        let number = value.parse::<i64>().unwrap_or(0);

        match event.as_str() {
            "map" => mapped = true,
            name if name == blur_event => {
                blurred = true;
                samples.blur_events += 1;
            }
            "blur-prewarm-pending" => blurred = true,
            "blur-ns" => samples.blur_ms.push(number as f64 / 1e6),
            "blur-prewarm-ns" if samples.prewarm_ns.is_none() => samples.prewarm_ns = Some(number),
            "blur-bytes" => samples.blur_cache_bytes.push(number),
            "compose-idle-ns" => samples.idle_compose_ns.push(number as f64),
            name if name == compose_event => {
                if mapped && samples.cold_compose_ns.is_none() {
                    samples.cold_compose_ns = Some(number);
                }

                if (mapped || !ranking) && (mode != MODE_ANIMATE || blurred) {
                    samples.compose_ns.push(number);
                }

                blurred = false;
            }
            _ => {}
        }
    }

    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, value: i64) -> Vec<String> {
        vec![name.to_owned(), value.to_string()]
    }

    #[test]
    fn ranking_skips_frames_before_the_map() {
        let events = [
            row("compose-ns", 9),
            row("map", 0),
            row("compose-ns", 7),
            row("compose-ns", 8),
        ];
        let samples = collect_samples(&events, "redraw", true, false);

        assert_eq!(samples.compose_ns, vec![7, 8]);
        assert_eq!(samples.cold_compose_ns, Some(7));
    }

    #[test]
    fn animate_counts_only_frames_with_a_pending_blur() {
        let events = [
            row("map", 0),
            row("compose-ns", 5),
            row("blur", 1),
            row("compose-ns", 6),
        ];
        let samples = collect_samples(&events, "animate", false, false);

        assert_eq!(samples.compose_ns, vec![6]);
        assert_eq!(samples.blur_events, 1);
    }
}
