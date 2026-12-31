//! Every known optimization switch name: the single source for `opt!`, `opt_pick!`,
//! `opt_verify!`, `opt_active!` and `with_opt`. `just opt lint` fails a site whose name is not
//! listed here (a misspelling would otherwise read as a switch that never fires) and a listed
//! name no site uses. Remove a name together with its last site.

/// Known switch names, one per line (`just opt lint` parses these lines).
pub const KNOWN: &[&str] = &[
    "damage-neighbors",
    "dmabuf-scanout-feedback",
    "files-thumb-cancel",
    "files-thumb-read",
    "hdr-damage-area",
    "image-png-rows",
    "kms-damage-clips",
    "kms-hw-gamma",
    "launcher-index-cache",
    "motion-with-callbacks",
    "overlay-translucent-blend",
    "sdr-stage-effective",
    "tile-bulk-trim",
    "vk-backdrop-fill",
    "vk-backdrop-reuse",
    "vk-clip-viewport",
    "vk-pipeline-cache",
    "vk-pipeline-prebuild",
    "vrr-cursor-only",
    "xdg-suspended-state",
];

/// Whether `name` is a known switch.
pub fn known(name: &str) -> bool {
    KNOWN.contains(&name)
}
