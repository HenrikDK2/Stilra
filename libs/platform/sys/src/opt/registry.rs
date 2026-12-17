//! Every known optimization switch name: the single source for `opt!`, `opt_pick!`,
//! `opt_verify!`, `opt_active!` and `with_opt`. `just opt lint` fails a site whose name is not
//! listed here (a misspelling would otherwise read as a switch that never fires) and a listed
//! name no site uses. Remove a name together with its last site.

/// Known switch names, one per line (`just opt lint` parses these lines).
pub const KNOWN: &[&str] = &[
    "animations-config-cache",
    "dma-release-holds-once",
    "dmabuf-scanout-feedback",
    "dump-kernel-on-worker",
    "dump-rollup-from-smaps",
    "early-frame-callbacks",
    "evdev-short-read",
    "files-heap-tune",
    "files-history-cap",
    "files-list-fused-stat",
    "font-mmap-files",
    "font-shape-plan-cache",
    "gpu-implicit-fence",
    "hdr-direct-encode",
    "hdr-gpu-skip-swap",
    "icon-disk-cache",
    "icon-parallel-decode",
    "idle-lib-zap",
    "keymap-worker",
    "kms-damage-clips",
    "kms-dumb-lazy",
    "kms-hw-gamma",
    "kms-lead-floor-1ms",
    "kms-lead-tail",
    "launcher-index-cache",
    "lead-excl-client-wait",
    "login-handoff-copy",
    "panel-minute-heap-trim",
    "profile-capture-spill",
    "profile-dump-freeze",
    "profile-dump-trim",
    "profile-lane-mmap",
    "profile-lane-packed",
    "scanout-double-buffer",
    "sdr-stage-effective",
    "scroll-blit-fractional",
    "scroll-snap-fractional",
    "shared-fence-timer",
    "shm-import-retry",
    "vk-global-priority",
    "vk-llvm-dontneed",
    "vk-llvm-pageout",
    "vk-pipeline-cache",
    "vk-pipeline-prebuild",
    "wm-cleanup-quiet-poll",
    "wm-cleanup-skip-empty",
    "wm-downscale-scaled",
    "wm-heap-trim-dump",
    "wm-heap-tune",
    "xdg-suspended-state",
];

/// Whether `name` is a known switch.
pub fn known(name: &str) -> bool {
    KNOWN.contains(&name)
}
