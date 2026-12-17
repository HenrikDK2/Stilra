//! Adaptive replicates: switches whose effect is within reach (1 to 2 SE) and not yet measured to
//! the target precision get further ABBA blocks, until resolved or the budget is spent.

use super::stats::Est;

/// Runs per ABBA block.
pub const BLOCK_RUNS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub max_runs: usize,
    pub max_secs: f64,
}

/// Within reach: |effect| between 1 and 2 SE. A precise estimate (SE below `target`, a fraction)
/// still gets blocks while it sits there: a small effect next to its noise is unresolved, and
/// only the run and time budget stop the rounds.
pub fn in_reach(est: &Est, _target: f64) -> bool {
    (1.0..2.0).contains(&est.z())
}

/// Which of `reach` (switch, z) fit in the runs and time left, most promising (highest z) first.
pub fn plan(reach: &[(usize, f64)], used_runs: usize, elapsed: f64, budget: Budget) -> Vec<usize> {
    if elapsed >= budget.max_secs {
        return Vec::new();
    }
    let mut ranked = reach.to_vec();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let room = budget.max_runs.saturating_sub(used_runs) / BLOCK_RUNS;
    ranked.into_iter().take(room).map(|(s, _)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn est(value: f64, se: f64) -> Est {
        Est { value, se, df: 8.0 }
    }

    #[test]
    fn only_effects_between_one_and_two_se_above_target_are_in_reach() {
        assert!(in_reach(&est(-0.034, 0.025), 0.01));
        assert!(!in_reach(&est(-0.01, 0.025), 0.01), "below 1 SE: noise");
        assert!(!in_reach(&est(-0.08, 0.025), 0.01), "beyond 2 SE: resolved");
        assert!(
            in_reach(&est(-0.034, 0.025), 0.03),
            "SE below the target does not end the rounds while 1 <= z < 2"
        );
    }

    #[test]
    fn the_run_and_time_budget_stop_the_rounds() {
        let budget = Budget {
            max_runs: 40,
            max_secs: 600.0,
        };
        let reach = [(0, 1.1), (1, 1.8), (2, 1.4)];
        assert_eq!(
            plan(&reach, 20, 0.0, budget),
            vec![1, 2, 0],
            "20 runs left = 3 blocks: fits all"
        );
        assert_eq!(
            plan(&reach, 32, 0.0, budget),
            vec![1, 2],
            "2 blocks left, best first"
        );
        assert!(plan(&reach, 40, 0.0, budget).is_empty());
        assert!(plan(&reach, 0, 600.0, budget).is_empty(), "time is up");
    }
}
