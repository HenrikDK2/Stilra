use super::{Mode, parse_on};

fn options(flags: &[&str]) -> Result<super::Options, String> {
    let args: Vec<_> = std::iter::once(".")
        .chain(flags.iter().copied())
        .map(str::to_owned)
        .collect();
    parse_on(&args, None)
}

#[test]
fn hidden_windows_are_explicit_positive_counts_independent_of_flag_order() {
    let default = options(&["--hidden-workspace"]).unwrap();
    assert_eq!(default.mix.windows, 20);
    assert_eq!(
        (
            default.mix.firefox,
            default.mix.files,
            default.mix.terminals
        ),
        (0, 0, 0)
    );
    for flags in [
        vec!["--windows", "7", "--hidden-workspace"],
        vec!["--hidden-workspace", "--windows", "7"],
    ] {
        assert_eq!(options(&flags).unwrap().mix.windows, 7);
    }
    for value in ["0", "-1", "1.5", "184467440737095516160"] {
        assert!(options(&["--hidden-workspace", "--windows", value]).is_err());
    }
}

#[test]
fn fixtures_directory_is_for_the_mixed_run_only() {
    let parsed = options(&["--fixtures", "out/fix"]).unwrap();
    assert_eq!(
        parsed.fixtures.as_deref(),
        Some(std::path::Path::new("out/fix"))
    );
    assert!(options(&[]).unwrap().fixtures.is_none());
    for flag in ["--hidden-workspace", "--desktop-only", "--focus-only"] {
        assert!(options(&["--fixtures", "d", flag]).is_err(), "{flag}");
    }
    assert!(options(&["--fixtures"]).is_err());
}

#[test]
fn hidden_workload_rejects_conflicting_modes_and_ignored_mix_options() {
    for flag in ["--focus-only", "--desktop-only"] {
        assert!(options(&["--hidden-workspace", flag]).is_err());
        assert!(options(&[flag, "--hidden-workspace"]).is_err());
    }
    for flag in [
        "--firefox",
        "--files",
        "--terminals",
        "--workspaces",
        "--rounds",
    ] {
        assert!(options(&["--hidden-workspace", flag, "0"]).is_err());
    }
}

#[test]
fn render_node_is_an_explicit_hidden_only_device_request() {
    assert!(options(&["--render-node", "/dev/dri/renderD128"]).is_err());
    for node in [
        "0",
        "renderD128",
        "/tmp/device",
        "/dev/dri/renderD",
        "/dev/dri/renderD128/../renderD129",
    ] {
        assert!(options(&["--hidden-workspace", "--render-node", node]).is_err());
    }
    let selected =
        options(&["--hidden-workspace", "--render-node", "/dev/dri/renderD129"]).unwrap();
    assert_eq!(
        selected.render_node.unwrap().to_str(),
        Some("/dev/dri/renderD129")
    );
}

#[test]
fn established_mixed_desktop_and_focus_defaults_are_unchanged() {
    let mixed = options(&[]).unwrap();
    assert_eq!(
        (
            mixed.mix.windows,
            mixed.mix.firefox,
            mixed.mix.files,
            mixed.mix.terminals
        ),
        (100, 3, 4, 6)
    );
    assert_eq!((mixed.workspaces, mixed.rounds), (5, 2));
    assert!(mixed.mode == Mode::Mixed && mixed.render_node.is_none());
    assert_eq!(options(&["--desktop-only"]).unwrap().mode, Mode::Desktop);
    assert_eq!(options(&["--focus-only"]).unwrap().mode, Mode::Focus);
    assert!(options(&["--desktop-only", "--focus-only"]).is_err());
}

#[test]
fn panel_services_belong_to_the_mixed_run_with_a_panel() {
    // Mixed runs with a panel serve the panel's services by default.
    assert!(options(&[]).unwrap().workloads.panel_services);
    assert!(!options(&["--no-services"]).unwrap().workloads.any());
    assert!(!options(&["--rounds", "0"]).unwrap().workloads.any());
    for flag in ["--hidden-workspace", "--desktop-only", "--focus-only"] {
        assert!(!options(&[flag]).unwrap().workloads.any());
    }
    assert!(
        options(&["--panel-services"])
            .unwrap()
            .workloads
            .panel_services
    );
    assert!(
        options(&["--rounds", "3", "--panel-services"])
            .unwrap()
            .workloads
            .panel_services
    );
    for flag in ["--hidden-workspace", "--desktop-only", "--focus-only"] {
        assert!(options(&[flag, "--panel-services"]).is_err());
        assert!(options(&["--panel-services", flag]).is_err());
    }
    // The spawn-only run has no panel, whatever the flag order.
    assert!(options(&["--panel-services", "--rounds", "0"]).is_err());
    assert!(options(&["--rounds", "0", "--panel-services"]).is_err());
}

#[test]
fn workload_flags_are_independent_and_share_the_mixed_run_rules() {
    let all = options(&["--panel-services", "--zerotier", "--notify-burst"]).unwrap();
    assert!(
        all.workloads.panel_services
            && all.workloads.zerotier
            && all.workloads.notify_burst
            && all.workloads.any()
    );
    let none = options(&["--no-services"]).unwrap();
    assert!(!none.workloads.zerotier && !none.workloads.notify_burst && !none.workloads.any());
    assert!(
        options(&[]).unwrap().workloads.zerotier && options(&[]).unwrap().workloads.notify_burst
    );
    let one = options(&["--no-services", "--zerotier"]).unwrap();
    assert!(one.workloads.zerotier && !one.workloads.notify_burst);
    for flag in ["--zerotier", "--notify-burst"] {
        assert!(options(&[flag, "--desktop-only"]).is_err());
        assert!(options(&[flag, "--hidden-workspace"]).is_err());
        assert!(options(&["--rounds", "0", flag]).is_err());
    }
}

#[test]
fn quick_and_only_expand_to_plain_flags_that_later_flags_override() {
    let quick = options(&["--quick"]).unwrap();
    assert_eq!(
        (
            quick.mix.windows,
            quick.mix.firefox,
            quick.rounds,
            quick.probes
        ),
        (16, 0, 1, false)
    );
    assert_eq!(
        options(&["--quick", "--windows", "30"])
            .unwrap()
            .mix
            .windows,
        30
    );
    assert!(options(&[]).unwrap().probes);
    assert_eq!(options(&["--only", "desktop"]).unwrap().mode, Mode::Desktop);
    assert_eq!(options(&["--only", "focus"]).unwrap().mode, Mode::Focus);
    let notify = options(&["--only", "notify"]).unwrap().workloads;
    assert!(notify.notify_burst && !notify.zerotier && !notify.panel_services);
    assert!(!options(&["--only", "mixed"]).unwrap().probes);
    assert!(options(&["--only", "nothing"]).is_err());
    assert!(options(&["--only"]).is_err());
}

#[test]
fn opt_mask_is_kept_verbatim() {
    assert_eq!(options(&[]).unwrap().opt, None);
    assert_eq!(
        options(&["--opt", "all,-fast-path"])
            .unwrap()
            .opt
            .as_deref(),
        Some("all,-fast-path")
    );
    assert!(options(&["--opt"]).is_err());
}

#[test]
fn journeys_are_named_workloads_and_smoke_is_light() {
    let smoke = options(&["--smoke"]).unwrap();
    assert_eq!(smoke.mode, Mode::Journey);
    assert!(!smoke.perf && smoke.workspaces == 1);
    for name in [
        "hdr",
        "late-fence",
        "shm-refused",
        "idle-wake",
        "scale2",
        "churn",
        "ux",
    ] {
        let only = options(&["--only", name]).unwrap();
        assert_eq!(only.mode, Mode::Journey);
        assert!(options(&["--journey", name]).is_ok());
    }
    assert!(options(&["--journey", "nope"]).is_err());
    assert!(options(&["--journey", "hdr", "--firefox", "1"]).is_err());
    assert!(options(&["--journey", "hdr", "--panel-services"]).is_err());
    assert!(options(&["--journey", "hdr", "--render-node", "/dev/dri/renderD128"]).is_ok());
}

#[test]
fn stress_journeys_set_outputs_and_scale_and_reject_mixed_flags() {
    use super::Journey;
    let o = options(&["--only", "scale-outputs"]).unwrap();
    assert_eq!(Journey::ScaleOutputs.setup(&o).1, 3);
    assert_eq!(Journey::ScaleHidpi.setup(&o).0, "1.5");
    assert_eq!(Journey::ContendCpu.setup(&o), (o.scale.clone(), 1));
    for name in [
        "contend-cpu",
        "contend-io",
        "contend-mem",
        "scale-windows",
        "scale-hdr",
    ] {
        assert_eq!(options(&["--only", name]).unwrap().mode, Mode::Journey);
        assert!(options(&["--journey", name, "--firefox", "1"]).is_err());
    }
}

#[test]
fn the_simulated_display_takes_a_seeded_gpu_model() {
    use super::Display;
    let sim = |model: &str, seed| {
        Some(Display {
            model: model.into(),
            seed,
        })
    };
    assert_eq!(options(&[]).unwrap().display, None);
    assert_eq!(
        options(&["--display", "sim"]).unwrap().display,
        sim("under", 1)
    );
    let flags = [
        "--gpu-seed",
        "7",
        "--display",
        "sim",
        "--gpu-model",
        "bursty",
    ];
    assert_eq!(options(&flags).unwrap().display, sim("bursty", 7));
    assert!(
        options(&["--journey", "smoke", "--display", "sim"])
            .unwrap()
            .display
            .is_some()
    );
    assert!(options(&["--display", "kms"]).is_err());
    assert!(options(&["--gpu-model", "near"]).is_err());
    assert!(options(&["--hidden-workspace", "--display", "sim"]).is_err());
}
