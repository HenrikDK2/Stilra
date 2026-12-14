//! Required document groups and task-area selection. Paths only select these known sources.

use super::agent_paths;

pub const GENERAL: &[&str] = &["docs/architecture/architecture.md"];
pub const PACKAGE_MAP: &str = "docs/architecture/architecture-layout-1.md";
pub const PLATFORM_MAP: &str = "docs/architecture/architecture-layout-2.md";
pub const SERVICE_MAP: &str = "docs/architecture/architecture-layout-3.md";
pub const INTEGRATION_MAP: &str = "docs/architecture/architecture-layout-4.md";
pub const DESIGN: &str = "docs/architecture/design-language.md";
pub const APP_API: &str = "docs/architecture/app-api.md";
pub const FILES: &str = "docs/behavior/behavior-files.md";
pub const PANEL: &str = "docs/behavior/behavior-panel.md";
pub const SURFACES: &str = "docs/behavior/behavior-surfaces.md";
pub const CAPTURE: &str = "docs/behavior/behavior-capture.md";
pub const SESSION_DOC: &str = "docs/behavior/behavior-session.md";
pub const INPUT_DOC: &str = "docs/behavior/behavior-input.md";
pub const WINDOWING: &str = "docs/behavior/behavior-windowing.md";
pub const RENDERING_DOC: &str = "docs/behavior/behavior-rendering.md";
pub const DIAGNOSTICS: &str = "docs/behavior/behavior-diagnostics.md";

pub const UI: &[&str] = &[DESIGN, APP_API, "docs/behavior/behavior.md"];
pub const UI_FILES: &[&str] = &[DESIGN, APP_API, FILES];
pub const UI_PANEL: &[&str] = &[DESIGN, APP_API, PANEL];
pub const UI_SURFACES: &[&str] = &[DESIGN, APP_API, SURFACES];
pub const UI_CAPTURE: &[&str] = &[DESIGN, APP_API, CAPTURE];
pub const UI_SESSION: &[&str] = &[DESIGN, APP_API, SESSION_DOC];
pub const UI_RENDERING: &[&str] = &[DESIGN, APP_API, RENDERING_DOC];
pub const RENDERING: &[&str] = &[
    RENDERING_DOC,
    "docs/behavior/behavior-backends.md",
    "docs/behavior/behavior-display.md",
];
pub const INPUT: &[&str] = &[INPUT_DOC, WINDOWING];
pub const SESSION: &[&str] = &[SESSION_DOC];
pub const CONFIG: &[&str] = &["docs/behavior/behavior-config.md"];
pub const PERFORMANCE: &[&str] = &[
    "docs/architecture/profiler.md",
    "docs/architecture/profiler-diagnosis.md",
    "docs/architecture/benchmark-weights.md",
    DIAGNOSTICS,
];
pub const TRACE: &[&str] = &[
    "docs/architecture/trace-contract.md",
    "docs/architecture/trace-resources.md",
    "docs/architecture/trace-work.md",
];
pub const DEPENDENCIES: &[&str] = &["docs/architecture/dependencies.md"];
pub const TESTING: &[&str] = &["docs/testing/journey.md", "docs/testing/hardware-test.md"];
pub const TOOLING: &[&str] = &[
    "docs/development/dev-shell.md",
    "docs/development/checks.md",
    SERVICE_MAP,
];
pub const NIX: &[&str] = &[
    "docs/nix/nix.md",
    "docs/nix/nix-setup.md",
    "docs/nix/nix-nixos.md",
    "docs/testing/journey-nixos-vm.md",
    INTEGRATION_MAP,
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

pub fn documents() -> Vec<&'static str> {
    AREAS
        .iter()
        .flat_map(|(_, docs)| docs.iter().copied())
        .chain(agent_paths::documents())
        .collect()
}
