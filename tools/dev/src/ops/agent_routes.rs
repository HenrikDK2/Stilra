//! Required document groups and task-area selection. Paths only select these known sources.

use super::agent_paths;

pub const GENERAL: &[&str] = &["docs/development/architecture.md"];
pub const SOURCE_MAP: &str = "docs/reference/source-map.md";
pub const PROFILER_RULES: &str = "docs/reference/profiler-rules.md";
pub const BENCHMARK_WEIGHTS: &str = "docs/reference/benchmark-weights.md";
pub const DESIGN: &str = "docs/development/design.md";
pub const APP_API: &str = "docs/development/architecture.md";
pub const FILES: &str = "docs/usage/files.md";
pub const PANEL: &str = "docs/usage/panel.md";
pub const SURFACES: &str = "docs/usage/apps.md";
pub const CAPTURE: &str = "docs/usage/capture.md";
pub const SESSION_DOC: &str = "docs/usage/session.md";
pub const INPUT_DOC: &str = "docs/usage/shortcuts.md";
pub const WINDOWING: &str = "docs/usage/desktop.md";
pub const RENDERING_DOC: &str = "docs/usage/display.md";
pub const DIAGNOSTICS: &str = "docs/usage/troubleshooting.md";

pub const UI: &[&str] = &[DESIGN, APP_API, "docs/usage/desktop.md"];
pub const UI_FILES: &[&str] = &[DESIGN, APP_API, FILES];
pub const UI_PANEL: &[&str] = &[DESIGN, APP_API, PANEL];
pub const UI_SURFACES: &[&str] = &[DESIGN, APP_API, SURFACES];
pub const UI_CAPTURE: &[&str] = &[DESIGN, APP_API, CAPTURE];
pub const UI_SESSION: &[&str] = &[DESIGN, APP_API, SESSION_DOC];
pub const UI_RENDERING: &[&str] = &[DESIGN, APP_API, RENDERING_DOC];
pub const RENDERING: &[&str] = &[RENDERING_DOC];
pub const INPUT: &[&str] = &[INPUT_DOC, WINDOWING];
pub const SESSION: &[&str] = &[SESSION_DOC];
pub const CONFIG: &[&str] = &["docs/usage/configuration.md"];
pub const PERFORMANCE: &[&str] = &[
    "docs/development/performance.md",
    "docs/development/profiling.md",
    DIAGNOSTICS,
];
pub const MEMORY: &[&str] = &["docs/development/memory-profiling.md"];
pub const HIDDEN_WORKSPACE: &[&str] = &["docs/development/hidden-workspaces.md"];
pub const TRACE: &[&str] = &["docs/reference/trace.md", "docs/development/profiling.md"];
pub const DEPENDENCIES: &[&str] = &["docs/development/architecture.md"];
pub const TESTING: &[&str] = &["docs/development/testing.md"];
pub const TOOLING: &[&str] = &["docs/development/checks.md"];
pub const CONTEXT: &[&str] = &["docs/development/context.md"];
pub const SETUP: &[&str] = &["docs/development/README.md"];
pub const NIX: &[&str] = &[
    "docs/usage/install.md",
    "docs/usage/nix.md",
    "docs/development/testing.md",
];

const AREAS: &[(&str, &[&str])] = &[
    ("general", GENERAL),
    ("ui", UI),
    ("rendering", RENDERING),
    ("input", INPUT),
    ("session", SESSION),
    ("config", CONFIG),
    ("performance", PERFORMANCE),
    ("dependencies", DEPENDENCIES),
    ("testing", TESTING),
    ("tooling", TOOLING),
    ("nix", NIX),
];

pub fn names() -> String {
    AREAS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn area(name: &str) -> Option<&'static [&'static str]> {
    AREAS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, docs)| *docs)
}

pub fn for_path(path: &str) -> Vec<&'static str> {
    let mut documents = agent_paths::select(path);
    let parts: Vec<&str> = path.split('/').collect();

    if matches!(parts.last(), Some(&"Cargo.toml" | &"Cargo.lock")) {
        documents.extend_from_slice(DEPENDENCIES);
    }

    if parts
        .iter()
        .any(|part| matches!(*part, "config" | "config.rs"))
    {
        documents.extend_from_slice(CONFIG);
    }

    if parts
        .iter()
        .any(|part| matches!(*part, "trace" | "trace.rs"))
    {
        documents.extend_from_slice(TRACE);
    }

    if !path.starts_with("tools/")
        && (parts
            .iter()
            .any(|part| matches!(*part, "tests" | "testing"))
            || path.ends_with("_tests.rs")
            || path.ends_with("/tests.rs"))
    {
        documents.extend_from_slice(TESTING);
    }

    documents
}

pub fn classifies(path: &str) -> bool {
    agent_paths::classifies(path)
}

pub fn documents() -> Vec<&'static str> {
    AREAS
        .iter()
        .flat_map(|(_, docs)| docs.iter().copied())
        .chain(agent_paths::documents())
        .collect()
}
