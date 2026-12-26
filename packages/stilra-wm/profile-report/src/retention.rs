pub fn priority(name: &str) -> bool {
    crate::frames::is_stage_sample(name)
        || matches!(
            name,
            "event-handler"
                | "repaint-wait"
                | "commit-schedule"
                | "prepare-draw"
                | "output-frame"
                | "frame-surface"
                | "surface-owner"
                | "frame-rejected"
                | "frame-repaint"
                | "frame-repaint-armed"
                | "frame-repaint-wake"
                | "frame-compose"
                | "frame-gpu-fence"
                | "frame-client-wait"
                | "frame-fence-signalled"
                | "frame-demand"
                | "frame-cursor-only"
                | "motion-cpu"
                | "compose-damage"
                | "cursor-path"
                | "cursor-refused"
                | "frame-test-gpu-done"
                | "sim-gpu-frame"
                | "sim-gpu-late"
                | "frame-planes"
                | "frame-direct"
                | "frame-atomic"
                | "page-flip"
                | "kms-frame-callbacks"
                | "presentation-feedback"
                | "present"
                | "present_kernel_ns"
                | "gpu-done"
                | "submit"
                | "fence"
                | "compose"
                | "scale"
                | "syncobj-wait"
                | "surface-readback"
                | "surface-resample"
                | "surface-buffer"
                | "surface-applied"
                | "client-commit"
                | "surface-commit"
        )
}

#[test]
fn attribution_chain_shares_frame_retention_priority() {
    for name in [
        "output-frame",
        "frame-surface",
        "surface-owner",
        "surface-applied",
        "client-commit",
        "surface-commit",
    ] {
        assert!(priority(name), "{name}");
    }
}
