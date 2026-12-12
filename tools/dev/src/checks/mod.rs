//! Repository checks (`just lint` runs them): one module per check, each listed in `COMMANDS`.

mod advisories;
mod attribution;
mod budget;
mod cargo_runs;
mod context;
mod context_cli;
mod context_derive;
mod context_search;
mod context_show;
#[cfg(test)]
mod context_tests;
mod crates;
mod crates_scan;
mod deps;
mod doccontext;
mod docs;
mod guards;
mod lines;
mod lint;
mod perfdoc;
mod pystyle;
mod quality;
mod quality_api;
mod quality_mask;
mod rustfmt;
mod scope;
mod sources;
mod switches;
mod switches_bin;
mod uihome;
mod vclock;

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
        name: "check-lines",
        help: "300 code-line limit for tracked sources",
        run: lines::run,
    },
    Command {
        name: "check-budget",
        help: "size caps of the mandatory agent instructions",
        run: budget::run,
    },
    Command {
        name: "check-attribution",
        help: "no co-author or tool attribution in commits and files",
        run: attribution::run,
    },
    Command {
        name: "check-vclock",
        help: "real-time reads outside the allowlist",
        run: vclock::run,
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
        help: "docs reachability, dangling docs paths, broken links, provenance tags",
        run: docs::run,
    },
    Command {
        name: "check-perf-doc",
        help: "performance rules stay short; measured commits update them",
        run: perfdoc::run,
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
        name: "check-quality",
        help: "API/test names against baseline [FILES...|--baseline|--update]",
        run: quality::run,
    },
    Command {
        name: "task-context",
        help: "context index lookup: check|list|search|show|gates",
        run: context_cli::run,
    },
    Command {
        name: "docs-context",
        help: "docs headings and budget audit: find QUERY | check [--strict-size]",
        run: doccontext::run,
    },
    Command {
        name: "check-python",
        help: "ruff check and format check of Python sources",
        run: pystyle::run,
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
        name: "scope",
        help: "branch scope for scripts: changes|affected (exit 3: whole workspace)",
        run: scope::run,
    },
];
