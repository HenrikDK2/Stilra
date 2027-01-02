//! Exceptions to the crate-graph rules in `crates.rs`: component tiers, test-only and harness
//! edges, and the sys-crate edges. Each entry carries its reason; stale entries fail the check.

/// Crates split out of a component, lowest tier first. A listed crate depends only on listed
/// crates of a lower tier in its component; unlisted crates of the component (the composition
/// root and tools) sit on top. Keeps extracted component crates from reaching back into their
/// composition root.
pub(super) const COMPONENT_TIERS: &[(&str, &[&str])] = &[
    (
        "stilra-files",
        &[
            "files-core",
            "stilra-samba-admin-api",
            "stilra-samba-client",
            "stilra-samba-admin",
            "stilra-share-guard-policy",
            "stilra-share-guard",
            "files-folder-size",
            "files-network-ops",
            "files-devices",
            "files-thumb",
            "files-transfer",
            "files-archiver",
            "files-fileops",
            "files-ops",
            "files-properties",
            "files-sidebar",
            "files-sharing-ui",
            "files-network-ui",
            "files-dialogs",
            "files-ops-ui",
            "files-menu",
            "files-navigation",
            "files-view",
            "files-picker",
            "files-app-state",
            "files-app-nav",
            "files-app-ops",
            "files-app-input",
        ],
    ),
    (
        "stilra-panel",
        &[
            "panel-media",
            "panel-zerotier-model",
            "panel-zerotier-service",
            "panel-system",
            "panel-dashboard",
            "panel-dashboard-ui",
            "panel-zerotier-ui",
            "panel-session",
            "panel-rail-tray",
            "panel-rail",
            "panel-render",
            "panel-input",
        ],
    ),
    (
        "stilra-screenshot",
        &[
            "screenshot-annotations",
            "screenshot-toolbar",
            "stilra-screenshot-editor",
        ],
    ),
    (
        "stilra-task-manager",
        &["task-core", "task-metrics", "task-views", "task-paint"],
    ),
    (
        "stilra-wm",
        &[
            "wm-testkit",
            "wm-core-api",
            "wm-settings",
            "wm-desktop-model",
            "wm-core",
            "wm-portal-picker-ui",
            "wm-portal-picker",
            "wm-portal-core",
            "wm-portal-capture",
            "wm-portal-shortcuts",
            "wm-output",
            "wm-effects",
            "wm-buffer",
            "wm-gpu",
            "wm-kms-api",
            "wm-kms-timing",
            "wm-kms-heads",
            "wm-kms-scanout",
            "wm-kms-plan",
            "wm-kms",
            "wm-ctl",
            "wm-capture",
            "wm-session-api",
            "wm-spawn",
            "wm-session",
            "wm-profile-probe",
            "wm-profile-report-api",
            "wm-profile-memory",
            "wm-input",
            "wm-xwayland",
            "wm-trace-model",
            "wm-view-model",
            "wm-surface-model",
            "wm-capture-model",
            "wm-commit-model",
            "wm-gpu-model",
            "wm-seat-model",
            "wm-scanout-model",
            "wm-diagnostics-model",
            "wm-shell-model",
            "wm-state",
            "wm-ops-base",
            "wm-capture-window",
            "wm-anim",
            "wm-commit-dmabuf",
            "wm-commit",
            "wm-commit-shm",
            "wm-focus",
            "wm-scene",
            "wm-window",
            "wm-testbed",
            "wm-links",
            "wm-idle",
            "wm-render",
            "wm-gpu-paint",
            "wm-commit-intake",
            "wm-compose",
            "wm-commit-pixels",
            "wm-hdr",
            "wm-color-ops",
            "wm-capture-ops",
            "wm-dispatch-base",
            "wm-capture-proto",
            "wm-surface-proto",
            "wm-input-base",
            "wm-boot",
            "wm-selection",
            "wm-gpu-scene",
            "wm-gpu-frame",
            "wm-backend-kms",
            "wm-backend-display",
            "wm-commit-apply",
            "wm-window-ops",
            "wm-proto-base",
            "wm-shell-proto",
            "wm-xwayland-ops",
            "wm-profile-glue",
            "wm-profile-report",
            "profile-base",
            "profile-symbols",
            "profile-proc",
            "profile-memory",
            "profile-frames",
            "profile-gpu",
            "profile-stacks",
            "profile-trace",
            "profile-report-cli",
        ],
    ),
];

/// Dev-dependency edges allowed for tests only: (crate, dependency, reason). They may break
/// the layer order and the libs-only rule.
pub(super) const TEST_ONLY: &[(&str, &str, &str)] = &[(
    "stilra-keymap",
    "stilra-test",
    "robustness tests use the shared allocation probe",
)];
/// Normal edges of test-harness libs crates. Allowed only while every dependent takes the
/// harness as a dev-dependency, so no product build links through it.
pub(super) const HARNESS: &[(&str, &str, &str)] = &[
    (
        "stilra-fakes",
        "stilra-dbus",
        "fake bus services speak the real D-Bus wire code",
    ),
    (
        "stilra-fakes",
        "stilra-wlclient",
        "fake compositor clients use the real client helpers",
    ),
    (
        "stilra-journey",
        "stilra-dbus",
        "journey harness inspects the fake session bus",
    ),
    (
        "stilra-journey",
        "stilra-image-api",
        "journey harness reads captured pixels",
    ),
    (
        "stilra-journey",
        "stilra-image-encode",
        "journey harness encodes captured frames",
    ),
    (
        "stilra-journey-boot",
        "stilra-dbus",
        "boot harness starts the session bus",
    ),
    (
        "stilra-journey-boot",
        "stilra-protocols",
        "boot harness speaks the compositor's test-control protocol",
    ),
];

/// Harness crates that depend on a [`HARNESS`] owner as a normal dependency without owning a
/// harness edge themselves: their own dependents must be dev-only too.
pub(super) const HARNESS_HOSTS: &[&str] = &["wm-journey"];

/// Reviewed normal edges from a tool to a libs crate: (tool, dependency, reason). The dependency
/// must stay a leaf with no other workspace dependency.
pub(super) const TOOL_EDGES: &[(&str, &str, &str)] = &[
    (
        "stilra-bench",
        "stilra-score",
        "shared weighted scoring, pure leaf, no unsafe",
    ),
    (
        "stilra-dev",
        "stilra-file-uri",
        "shared file URI encoding, pure leaf, no unsafe",
    ),
    (
        "stilra-bench",
        "stilra-fixtures",
        "stress writes the fixture format benches load, pure leaf, no unsafe",
    ),
];
