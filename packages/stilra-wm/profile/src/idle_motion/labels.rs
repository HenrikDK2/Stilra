//! Wire positions of the cursor-path and cursor-refused arguments.
pub(super) const PATHS: [&str; 3] = ["plane", "gpu-pass", "cpu-blend"];
pub(super) const REFUSALS: [&str; 18] = [
    "no-plane",
    "not-moved",
    "scene-dirty",
    "not-gpu-frame",
    "scanned-out",
    "modeset",
    "variable-refresh",
    "not-vsync",
    "may-tear",
    "plane-hidden",
    "sprite-too-big",
    "software-cursor-forced",
    "capture-blocks",
    "output-color",
    "sdr-output",
    "presented-direct",
    "dma-release-pending",
    "gpu-images-dirty",
];
