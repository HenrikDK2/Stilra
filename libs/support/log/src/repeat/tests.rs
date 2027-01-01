#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use super::*;

#[test]
fn repeat_gate_coalesces_within_window_and_flushes_on_change_or_expiry() {
    let gate = RepeatGate::new();
    let sig_a = hash_record(
        Level::Error,
        "kms",
        format_args!(" code=1"),
        format_args!("flip failed"),
    );
    let sig_b = hash_record(
        Level::Error,
        "kms",
        format_args!(" code=2"),
        format_args!("modeset fallback"),
    );

    assert!(matches!(
        gate.check(Level::Error, "kms", sig_a, 100),
        RepeatDecision::Emit(None)
    ));

    for step in 1..=10u64 {
        assert!(matches!(
            gate.check(Level::Error, "kms", sig_a, 100 + step * 1_000_000),
            RepeatDecision::Suppress
        ));
    }

    match gate.check(Level::Error, "kms", sig_b, 200_000_000) {
        RepeatDecision::Emit(Some(summary)) => {
            assert_eq!(summary.level, Level::Error);
            assert_eq!(summary.category(), "kms");
            assert_eq!(summary.count, 10);
        }
        _ => panic!("expected suppressed summary on message change"),
    }

    assert!(matches!(
        gate.check(Level::Error, "kms", sig_b, 300_000_000),
        RepeatDecision::Suppress
    ));
    assert!(matches!(
        gate.check(Level::Error, "kms", sig_b, 400_000_000),
        RepeatDecision::Suppress
    ));

    // After 1s window expires, same signature emits and reports the 2 suppressed repeats.
    match gate.check(Level::Error, "kms", sig_b, 200_000_000 + SUPPRESS_WINDOW_NS) {
        RepeatDecision::Emit(Some(summary)) => {
            assert_eq!(summary.count, 2);
            assert_eq!(summary.category(), "kms");
        }
        _ => panic!("expected suppressed summary on window expiry"),
    }

    assert!(matches!(
        gate.check(
            Level::Error,
            "kms",
            sig_b,
            200_000_000 + SUPPRESS_WINDOW_NS + 5
        ),
        RepeatDecision::Suppress
    ));

    let pending = gate.take_suppressed().expect("pending suppressed count");
    assert_eq!(pending.count, 1);
    assert!(gate.take_suppressed().is_none());
}

#[test]
fn concurrent_expiry_and_key_switch_never_falsely_suppress() {
    use std::sync::Barrier;

    let gate = RepeatGate::new();
    let barrier = Barrier::new(2);

    for round in 0..2_000u64 {
        let sig_a = round * 2 + 1;
        let sig_b = round * 2 + 2;
        assert!(matches!(
            gate.check(Level::Error, "alpha", sig_a, 100),
            RepeatDecision::Emit(None)
        ));

        let expired_ns = 100 + SUPPRESS_WINDOW_NS;
        std::thread::scope(|scope| {
            let t1 = scope.spawn(|| {
                barrier.wait();
                gate.check(Level::Error, "alpha", sig_a, expired_ns)
            });
            let t2 = scope.spawn(|| {
                barrier.wait();
                gate.check(Level::Warn, "beta", sig_b, expired_ns)
            });

            assert!(
                matches!(t1.join().unwrap(), RepeatDecision::Emit(None)),
                "expired old key must not falsely suppress during key switch (round {round})"
            );
            assert!(
                matches!(t2.join().unwrap(), RepeatDecision::Emit(None)),
                "single-shot new key must not falsely suppress (round {round})"
            );
        });
        assert!(gate.take_suppressed().is_none());
    }
}

#[test]
fn concurrent_repeat_storm_and_single_shot_keys_preserve_counts_and_attribution() {
    use std::sync::atomic::{AtomicU64, Ordering};

    fn record_alpha(summary: Option<SuppressedSummary>, reported: &AtomicU64) {
        if let Some(summary) = summary {
            assert_eq!(summary.category(), "alpha");
            assert_eq!(summary.level, Level::Error);
            reported.fetch_add(summary.count, Ordering::Relaxed);
        }
    }

    let gate = RepeatGate::new();
    let emitted = AtomicU64::new(0);
    let reported = AtomicU64::new(0);
    let spam_threads = 3u64;
    let spam_iters = 4_000u64;
    let switch_iters = 1_500u64;

    std::thread::scope(|scope| {
        for _ in 0..spam_threads {
            scope.spawn(|| {
                for step in 0..spam_iters {
                    if let RepeatDecision::Emit(summary) =
                        gate.check(Level::Error, "alpha", 42, 1_000 + step)
                    {
                        emitted.fetch_add(1, Ordering::Relaxed);
                        record_alpha(summary, &reported);
                    }
                }
            });
        }

        scope.spawn(|| {
            for idx in 0..switch_iters {
                let unique_sig = 10_000 + idx;
                let RepeatDecision::Emit(summary) =
                    gate.check(Level::Warn, "beta", unique_sig, 1_000 + idx)
                else {
                    panic!("unique single-shot key must never be suppressed");
                };

                emitted.fetch_add(1, Ordering::Relaxed);
                record_alpha(summary, &reported);

                if idx % 32 == 0 {
                    record_alpha(gate.take_suppressed(), &reported);
                }
            }
        });
    });

    record_alpha(gate.take_suppressed(), &reported);

    let total_calls = spam_threads * spam_iters + switch_iters;
    assert_eq!(
        emitted.load(Ordering::Relaxed) + reported.load(Ordering::Relaxed),
        total_calls
    );
}
