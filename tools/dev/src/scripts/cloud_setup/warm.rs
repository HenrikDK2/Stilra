//! Populate the same native build and dependency caches used by a development session.

use super::super::shared_cache::dependency_wrapper;
use super::{ExitCode, LOG, Setup, cmd, repo, var};

pub(super) fn native(setup: &mut Setup, exe: &str) -> ExitCode {
    setup.step(
        "fetch",
        600,
        &[cmd(&["cargo", "fetch", "--locked", "--quiet"])],
    );
    setup.step("guest", 600, &[cmd(&[exe, "cloud-packages", "guest"])]);
    setup.step("doctor", 60, &[cmd(&[exe, "doctor"])]);

    if !setup.failed {
        let warm = var("STILRA_CLOUD_WARM").unwrap_or_else(|| "flow".into());

        if warm == "flow" {
            let get = |key: &str| {
                setup
                    .env
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value.clone())
                    .or_else(|| var(key))
            };
            if let Some(wrapper) = dependency_wrapper(&get) {
                setup.env.push(("RUSTC_WRAPPER".into(), wrapper));
            }
        }

        match warm.as_str() {
            "flow" => setup.step(
                "flow",
                1500,
                &[cmd(&[
                    "cargo",
                    "flow-test",
                    "--locked",
                    "-p",
                    "stilra-wm",
                    "--test",
                    "unit",
                    "--no-run",
                ])],
            ),
            "bench-fast" | "release" => setup.step(
                "bench",
                1500,
                // Optimized builds keep per-package features, like shipped binaries.
                &[format!(
                    "env CARGO_RESOLVER_FEATURE_UNIFICATION=package \
                     cargo build --locked --profile {warm} -p stilra-wm -p wm-bench"
                )
                .split_whitespace()
                .map(String::from)
                .collect()],
            ),
            "none" => {}
            _ => {
                eprintln!("STILRA_CLOUD_WARM must be flow, bench-fast, release or none");
                return ExitCode::from(2);
            }
        }
    }

    let log = repo::root().join(LOG).display().to_string();
    setup.total(&log);

    if setup.failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
