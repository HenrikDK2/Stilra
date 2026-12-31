//! Every known optimization switch name: the single source for `opt!`, `opt_pick!`,
//! `opt_verify!`, `opt_active!` and `with_opt`. `just opt lint` fails a site whose name is not
//! listed here (a misspelling would otherwise read as a switch that never fires) and a listed
//! name no site uses. Remove a name together with its last site.

/// Known switch names, one per line (`just opt lint` parses these lines).
pub const KNOWN: &[&str] = &[
    "animations-config-cache",
    "damage-neighbors",
    "dmabuf-scanout-feedback",
    "dump-kernel-on-worker",
    "dump-rollup-from-smaps",
    "evdev-short-read",
    "files-heap-tune",
    "files-history-cap",
    "files-list-fused-stat",
    "files-meta-stat-at",
    "files-sort-once",
    "files-thumb-cancel",
    "files-thumb-parallel",
    "files-thumb-read",
    "font-mmap-files",
    "font-shape-plan-cache",
    "hdr-damage-area",
    "image-png-rows",
    "image-view-prefetch",
    "jpeg-dct-scale",
    "kms-damage-clips",
    "kms-hw-gamma",
    "launcher-index-cache",
    "login-handoff-copy",
    "motion-with-callbacks",
    "overlay-translucent-blend",
    "panel-minute-heap-trim",
    "profile-capture-spill",
    "profile-dump-freeze",
    "profile-lane-packed",
    "scroll-blit-fractional",
    "scroll-snap-fractional",
    "sdr-stage-effective",
    "shared-fence-timer",
    "tile-bulk-trim",
    "vk-backdrop-fill",
    "vk-backdrop-reuse",
    "vk-clip-viewport",
    "vk-global-priority",
    "vk-pipeline-cache",
    "vk-pipeline-prebuild",
    "vrr-cursor-only",
    "xdg-suspended-state",
];

/// Whether `name` is a known switch.
pub fn known(name: &str) -> bool {
    KNOWN.contains(&name)
}
