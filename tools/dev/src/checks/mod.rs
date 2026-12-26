//! Repository checks (`just lint` runs them): one module per check, each listed in `COMMANDS`.

mod actions_cache_report;
mod advisories;
mod allowlist;
mod audited_hashes;
mod build_shape;
mod cargo_runs;
mod ci_summary;
mod comparison;
mod crate_line_report;
mod crates;
mod crates_scan;
mod crates_tables;
mod de_smoke;
mod dead_pub;
mod deps;
mod desktop;
mod docs;
mod docs_anchors;
mod docs_recipes;
mod docs_style;
mod docs_sync;
mod docs_unfree;
mod ellipsis;
mod guards;
mod harness;
mod health;
pub(crate) mod journey_meta;
mod journey_skips;
mod lines;
mod lint;
mod opt;
mod opt_verify;
mod package_scope;
mod package_source;
mod perf;
mod perf_cache;
mod perf_decl;
mod perf_decl_scan;
mod perf_loops;
mod perf_names;
mod perf_run;
mod perf_scan;
mod pins;
mod quality;
mod quality_api;
mod quality_mask;
mod report;
mod review_size;
mod review_size_json;
mod rustfmt;
pub(crate) mod scope;
mod shaders;
mod shipped;
mod span_map;
mod stamp_sources;
mod step_summary;
mod structure;
mod switches;
mod switches_bin;
mod techniques;
mod test_cfg;
mod test_list;
#[cfg(test)]
mod tool_lines;
mod uihome;
mod unsettled;
mod vclock;
mod wm_pixels;

pub(super) use comparison::check_base;
pub(crate) use crates::{thin::thin_revisions, verified_references};

use crate::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "check-crates",
        help: "crate graph, layers, unsafe opt-outs, cross-component includes [--references FILE]",
        run: crates::run,
    },
    Command {
        name: "check-guards",
        help: "stored files, sockets, errors, journey risk; crate size advice [--baseline]",
        run: guards::run,
    },
    Command {
        name: "crate-sizes",
        help: "Rust src lines per crate as TAB rows: crate, lines, target, listed|default",
        run: guards::crate_sizes,
    },
    Command {
        name: "check-lines",
        help: "300 code-line limit for tracked sources",
        run: lines::run,
    },
    Command {
        name: "check-structure",
        help: "#[path] modules outside tests, and compositor modules that use a higher layer",
        run: structure::run,
    },
    Command {
        name: "check-dead-pub",
        help: "plain pub items named nowhere else in the workspace",
        run: dead_pub::run,
    },
    Command {
        name: "check-ellipsis",
        help: "string literals ending in an ellipsis outside the reviewed allowlist",
        run: ellipsis::run,
    },
    Command {
        name: "check-perf",
        help: "performance anti-patterns (stable sorts, linear lookups, loop allocation and I/O); escape with // perf-ok: reason",
        run: perf_run::run,
    },
    Command {
        name: "check-desktop",
        help: "journeys that opt out of the standard desktop outside the allowlist",
        run: desktop::run,
    },
    Command {
        name: "check-unsettled",
        help: "journey frame samples that skip the settle wait outside the allowlist",
        run: unsettled::run,
    },
    Command {
        name: "check-vclock",
        help: "real-time reads outside the allowlist",
        run: vclock::run,
    },
    Command {
        name: "check-build-shape",
        help: "build, test and clippy recipes share rustflags, linker, profile and test-switches",
        run: build_shape::run,
    },
    Command {
        name: "check-advisories",
        help: "audit Cargo.lock against RustSec [--no-fetch]",
        run: advisories::run,
    },
    Command {
        name: "check-deps",
        help: "direct dependency policy and the dependency register",
        run: deps::run,
    },
    Command {
        name: "check-docs",
        help: "docs length, reachability, dangling docs paths, broken links/anchors, unfree list",
        run: docs::run,
    },
    Command {
        name: "check-harness",
        help: "verify pinned harness, prompt order, overlays, provider parity, file references and word limits",
        run: harness::run,
    },
    Command {
        name: "doc-budget",
        help: "words left per capped docs page, fewest first [paths]",
        run: docs_style::budget,
    },
    Command {
        name: "check-docs-sync",
        help: "code changes require a project documentation update [--base REF]",
        run: docs_sync::run,
    },
    Command {
        name: "check-ui-home",
        help: "UI components live in libs/toolkit/ui [--catalog]",
        run: uihome::run,
    },
    Command {
        name: "check-test-switches",
        help: "test switches stay out of shipped binaries [--release|--binaries F...|--self-test]",
        run: switches::run,
    },
    Command {
        name: "check-test-list",
        help: "every test function runs, and every term of the CI test filters matches one (builds the tests)",
        run: test_list::run,
    },
    Command {
        name: "check-span-map",
        help: "the profiler's span table names existing functions and matches docs/reference/trace.md",
        run: span_map::run,
    },
    Command {
        name: "check-shipped",
        help: "every shipped program builds as its package does: release compiler, own features, no warnings",
        run: shipped::run,
    },
    Command {
        name: "opt",
        help: "opt! switch lifetimes: list | lint (owner tag, 14-day expiry)",
        run: opt::run,
    },
    Command {
        name: "opt-verify",
        help: "affected tests and wm-pixels with opt! switches on, both branches compared; bisects a failure [--switches A,B|--all-switches] [--no-pixels] [--profile F] [PATH...]",
        run: opt_verify::run,
    },
    Command {
        name: "de-smoke",
        help: "reviewed desktop smoke cases after a journey-catalog check [--list] [--logs DIR] [--shard I/N]",
        run: de_smoke::run,
    },
    Command {
        name: "wm-pixels",
        help: "WM pixel comparison, twice under the CI Vulkan environment: OUTPUT_DIR",
        run: wm_pixels::run,
    },
    Command {
        name: "check-quality",
        help: "API/test names against baseline [FILES...|--baseline|--update]",
        run: quality::run,
    },
    Command {
        name: "check-shaders",
        help: "committed SPIR-V against GLSL sources [--write]",
        run: shaders::run,
    },
    Command {
        name: "check-pins",
        help: "hand-written upstream ABIs in nix/upstream-pins.toml match flake.lock's nixpkgs releases",
        run: pins::run,
    },
    Command {
        name: "check-audited-hashes",
        help: "every audited Nix source file still matches its pinned sha256",
        run: audited_hashes::run,
    },
    Command {
        name: "package-scope",
        help: "Nix component scope vs locked Cargo metadata (needs nix) [COMPONENT: print its scope]",
        run: package_scope::run,
    },
    Command {
        name: "package-source",
        help: "real Nix source identities and isolated Cargo graphs [--identities-only] [--identity-report PATH]",
        run: package_source::run_command,
    },
    Command {
        name: "health",
        help: "fast static tree health in one process: fmt, opt lint, docs, line limit, agent harness, build shape, scoped Clippy",
        run: health::run,
    },
    Command {
        name: "lint",
        help: "every repository rule in one run: lint|preflight|docs",
        run: lint::run,
    },
    Command {
        name: "check-packages",
        help: "cargo check each library and binary crate [--scoped]",
        run: cargo_runs::run_packages,
    },
    Command {
        name: "clippy-scoped",
        help: "clippy over the crates the branch affects",
        run: cargo_runs::run_clippy,
    },
    Command {
        name: "lint-touched",
        help: "clippy -D warnings only for crates owning files changed against origin/dev",
        run: cargo_runs::run_touched,
    },
    Command {
        name: "journey-skips",
        help: "count journey skips in logs or stdin [--fail-on-skip] [LOG...]",
        run: journey_skips::run,
    },
    Command {
        name: "review-size",
        help: "staged Rust changes and Development-Log trailers as JSON [--base REF] [--message-file F]",
        run: review_size::run,
    },
    Command {
        name: "ci-summary",
        help: "Markdown table of measured command costs [command-metrics.jsonl]",
        run: ci_summary::run,
    },
    Command {
        name: "crate-line-report",
        help: "non-blocking crate size table, head versus base [TOOL [BASE_ROOT]]",
        run: crate_line_report::run,
    },
    Command {
        name: "actions-cache-report",
        help: "non-blocking Actions cache usage per key prefix (GH_TOKEN, GITHUB_REPOSITORY)",
        run: actions_cache_report::run,
    },
    Command {
        name: "stamp-sources",
        help: "age unchanged tracked files so a restored Cargo target stays fresh (CI)",
        run: stamp_sources::run,
    },
    Command {
        name: "scope",
        help: "branch scope for scripts: changes|affected (exit 3: whole workspace)",
        run: scope::run,
    },
];
