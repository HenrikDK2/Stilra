use super::*;

const DEFAULT: Shape = Shape {
    mix: (100, 3, 4, 6),
    workspaces: 5,
};

fn host(avail_mib: u64, cpus: usize) -> Host {
    Host {
        avail_mib,
        cpus,
        source: "test",
    }
}

#[test]
fn big_host_keeps_the_requested_mix() {
    let (shape, note) = fit(DEFAULT, Explicit::default(), host(64_000, 16));
    assert_eq!((shape, note), (DEFAULT, None));
}

#[test]
fn small_host_scales_down_and_says_why() {
    let (shape, note) = fit(DEFAULT, Explicit::default(), host(8_000, 8));
    assert!(cost_mib(shape.mix) <= 6_000, "{shape:?}");
    assert!(shape.mix.0 < 100 || shape.mix.1 < 3);
    let note = note.unwrap();
    assert!(
        note.contains("auto-sized") && note.contains("8000 MiB"),
        "{note}"
    );
}

#[test]
fn tiny_host_lands_on_the_quick_mix() {
    let (shape, _) = fit(DEFAULT, Explicit::default(), host(1_000, 2));
    assert_eq!(
        shape,
        Shape {
            mix: (16, 0, 1, 2),
            workspaces: 2
        }
    );
}

#[test]
fn explicit_flags_win() {
    let mut explicit = Explicit::default();
    explicit.set(Explicit::FIREFOX | Explicit::WINDOWS);
    let (shape, _) = fit(DEFAULT, explicit, host(8_000, 8));
    assert_eq!((shape.mix.0, shape.mix.1), (100, 3));
    let mut all = Explicit::default();
    all.set(
        Explicit::WINDOWS
            | Explicit::FIREFOX
            | Explicit::FILES
            | Explicit::TERMINALS
            | Explicit::WORKSPACES,
    );
    assert_eq!(fit(DEFAULT, all, host(500, 1)).0, DEFAULT);
}

#[test]
fn never_grows_a_smaller_request() {
    let quick = Shape {
        mix: (16, 0, 1, 2),
        workspaces: 2,
    };
    assert_eq!(
        fit(quick, Explicit::default(), host(8_000, 4)),
        (quick, None)
    );
}

#[test]
fn few_cpus_cap_the_window_count() {
    let (shape, note) = fit(DEFAULT, Explicit::default(), host(64_000, 2));
    assert_eq!(shape.mix.0, 60);
    assert!(note.unwrap().contains("2 CPUs"));
}

#[test]
fn reads_meminfo_and_cgroup_headroom() {
    assert_eq!(
        parse_meminfo("MemTotal: 9 kB\nMemAvailable:   2097152 kB\n"),
        Some(2048)
    );
    assert_eq!(parse_meminfo("MemTotal: 9 kB\n"), None);
    assert_eq!(parse_cgroup("4294967296\n", "1073741824\n"), Some(3072));
    assert_eq!(parse_cgroup("max\n", "1\n"), None);
}

#[test]
fn counts_online_cpu_lists() {
    assert_eq!(parse_cpu_list("0-3\n"), Some(4));
    assert_eq!(parse_cpu_list("0,2-3,8"), Some(4));
    assert_eq!(parse_cpu_list("x"), None);
}

#[test]
fn finds_the_memory_cgroup_path() {
    let v1 = "9:pids:/a\n4:memory:/process_api/x/bash\n0::/\n";
    assert_eq!(
        parse_self_cgroup(v1).as_deref(),
        Some("/process_api/x/bash")
    );
    assert_eq!(
        parse_self_cgroup("0::/user.slice\n").as_deref(),
        Some("/user.slice")
    );
    assert_eq!(parse_self_cgroup("9:pids:/a\n"), None);
}
