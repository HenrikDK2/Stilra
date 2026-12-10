//! Units, override flags and number formatting of the cost ranking rows.

use super::ranking_input::{CPU_OPERATION, PSS_OPERATION, STOCK_DRAG, WAKEUP_OPERATION};

const FRAME_NS: f64 = 1e9 / 120.0;
const STALL_NS: f64 = 50_000_000.0;
pub const STOCK_DRAG_BASELINE_P99_NS: f64 = 16_722_576.0;
const FRAME_ROWS: [&str; 14] = [
    "Client commit/frame",
    "Workspace switch",
    "Window map",
    "Window unmap",
    "Focus change",
    "Layout change",
    "Float drag",
    "Float resize",
    "Effects redraw",
    "Effects wallpaper fade",
    STOCK_DRAG,
    "Float drag over tile",
    "Float resize at visible edge",
    "Wallpaper transition frame",
];
pub const CONTINUOUS: [&str; 3] = [WAKEUP_OPERATION, PSS_OPERATION, CPU_OPERATION];

/// Display unit and weighting of an operation's cost.
pub struct CostUnit {
    pub priority: u8,
    pub factor: f64,
    pub unit: &'static str,
    pub weight: f64,
    pub impact_unit: &'static str,
}

/// Python `format(x, "g")`: six significant digits, no trailing zeros.
pub fn general(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }

    let sci = format!("{value:.5e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);

    if !(-4..6).contains(&exponent) {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let sign = if exponent < 0 { '-' } else { '+' };

        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }

    let fixed = format!("{:.*}", (5 - exponent) as usize, value);

    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}

/// Frame-budget and stall flags for one row.
pub fn override_flags(operation: &str, base: &str, p99: f64) -> Vec<&'static str> {
    let mut flags = Vec::new();

    if FRAME_ROWS.contains(&base) && p99 > FRAME_NS {
        flags.push("120 Hz miss");
    } else if operation == STOCK_DRAG && STOCK_DRAG_BASELINE_P99_NS > FRAME_NS {
        flags.push("120 Hz miss (loaded baseline)");
    }

    if !CONTINUOUS.contains(&operation) && p99 > STALL_NS {
        flags.push("stall");
    }

    flags
}

/// Display unit, sort priority and weighted impact of an operation.
pub fn cost_unit(operation: &str, p50: f64, rate: f64, has_flags: bool) -> CostUnit {
    let mut unit = CostUnit {
        priority: if has_flags { 0 } else { 1 },
        factor: 1e-6,
        unit: "ms",
        weight: p50 * rate / 1e9,
        impact_unit: "s/h",
    };

    if operation == CPU_OPERATION {
        unit.unit = "ms CPU/s";
    } else if operation == WAKEUP_OPERATION {
        unit = CostUnit {
            priority: 2,
            factor: 1.0,
            unit: "switch/s",
            weight: p50 * rate,
            impact_unit: "switch/h",
        };
    } else if operation == PSS_OPERATION {
        let factor = 1.0 / 1024.0;
        unit = CostUnit {
            priority: 3,
            factor,
            unit: "MiB",
            weight: p50 * factor * rate / 3600.0,
            impact_unit: "MiB·h/h",
        };
    }

    unit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_matches_python_g() {
        assert_eq!(general(108000.0), "108000");
        assert_eq!(general(0.25), "0.25");
        assert_eq!(general(0.125), "0.125");
        assert_eq!(general(1234567.0), "1.23457e+06");
        assert_eq!(general(0.00001234), "1.234e-05");
        assert_eq!(general(900.0), "900");
    }

    #[test]
    fn flags_and_units() {
        let none: Vec<&str> = Vec::new();

        assert_eq!(override_flags("Float drag", "Float drag", 5e6), none);
        assert_eq!(
            override_flags("Float drag", "Float drag", 9e6),
            ["120 Hz miss"]
        );
        assert_eq!(
            override_flags("Float drag", "Float drag", 6e7),
            ["120 Hz miss", "stall"]
        );
        assert_eq!(override_flags(PSS_OPERATION, PSS_OPERATION, 6e7), none);
        assert_eq!(cost_unit("PSS", 2048.0, 3600.0, false).weight, 2.0);
        assert_eq!(cost_unit("Idle wakeups", 2.0, 900.0, false).priority, 2);
    }
}
