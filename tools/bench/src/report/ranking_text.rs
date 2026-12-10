//! Heading, method notes and table header of the cost ranking page.

use super::ranking_cost::STOCK_DRAG_BASELINE_P99_NS;
use std::path::Path;

const TABLE_HEADER: &str = concat!(
    "| Operation · output · effects · HDR | Cost p50 | p95 | p99 | Frequency/h ",
    "| Weighted impact | Override flag | Owner module | p99 spread | Cold max (ms) ",
    "| Best competitor | Beats best? |"
);
const TABLE_RULE: &str =
    "| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | ---: | ---: | --- | --- |";

pub fn report_header(label: &str, source: &str, competitor: Option<&Path>) -> Vec<String> {
    let note = match competitor.and_then(Path::file_name) {
        Some(name) => {
            let name = name.to_string_lossy();
            format!(
                "Competitor source [{name}]({name}). Compare median key p50, static-client PSS \
                 and wakeups, and active CPU at a requested 120 Hz. \
                 Historical synthetic desktop runs lack a beats-best flag."
            )
        }
        None => "No competitor data.".to_owned(),
    };

    vec![
        "# Desktop cost ranking".to_owned(),
        String::new(),
        label.to_owned(),
        String::new(),
        format!(
            "Source [{source}]({source}). Three independent runs per row. \
             Costs are medians of run percentiles. \
             Spread is maximum minus minimum run p99, in the cost unit. \
             Cold max is the worst of the first five qualifying frames \
             across the three fixed-effects runs."
        ),
        String::new(),
        "Frame-budget and stall overrides lead. \
         Within each group, sort by p50 × frequency. \
         Stall threshold 50 ms. Switches and PSS have separate units and follow timed costs. \
         Configurations are alternatives. Latency spans overlap."
            .to_owned(),
        String::new(),
        format!(
            "The stock drag keeps its loaded-baseline override (p99 {:.3} ms, cde3900) when \
             fresh runs meet the budget. The row's costs come from the fresh runs.",
            STOCK_DRAG_BASELINE_P99_NS / 1e6
        ),
        String::new(),
        note,
        String::new(),
        TABLE_HEADER.to_owned(),
        TABLE_RULE.to_owned(),
    ]
}
