//! Part C: benchmarks, wm-bench drivers, profile analysis, table generators, fixtures.
//! Add submodules here and list them below.

mod capture;
mod capture_run;
mod client;
mod collector;
mod compare;
mod dmabuf_gpu;
mod driver;
mod env;
mod external;
mod fixture_io;
mod frame;
mod icc_fixture;
mod idle;
mod idle_cases;
mod idle_describe;
mod idle_evidence;
mod idle_extra;
mod idle_load;
mod idle_notify;
mod idle_probe;
mod idle_profile;
mod idle_report;
mod idle_roundtrip;
mod idle_run;
mod idle_scenarios;
mod idle_smaps;
mod ledger;
mod panel_assets;
mod planes;
mod private_bus;
mod proc;
mod report;
mod screenshot;
mod session;
mod share;
pub use stilra_tool_common::slot;
mod stage;
mod stats;
mod steps;
mod stress;
mod stress_load;
mod stress_ref;
mod stress_spans;
mod tearing;
mod umbrella;

use std::process::ExitCode;

pub use stilra_tool_common as common;
pub use stilra_tool_common::Command;

pub const COMMANDS: &[Command] = &[
    Command {
        name: "bench-tearing",
        help: concat!(
            "fullscreen video frame CPU and idle cost per tearing policy: ",
            "BIN_DIR [--smoke] [--kms-fake]"
        ),
        run: tearing::run,
    },
    Command {
        name: "bench-swipe",
        help: concat!(
            "touchpad swipe preview cost: RELEASE --output F [--binary B] [--samples N] ",
            "[--repeats N] [--size S] [--renderer R]"
        ),
        run: external::swipe::run,
    },
    Command {
        name: "bench-files",
        help: concat!(
            "Files browsing cost: RELEASE ",
            "[--suite SIZE MODE N | --thumbnails [SIZE] | --during-copy]"
        ),
        run: external::files::run,
    },
    Command {
        name: "bench-panel",
        help: concat!(
            "panel rail hover, drawer and tooltip cost: RELEASE [--suite N] [--size S] ",
            "[--services] [--layout | --workspace] [--smoke] [--profile]"
        ),
        run: external::panel::run,
    },
    Command {
        name: "bench-panel-blur",
        help: concat!(
            "rail blur cost over a photo wallpaper: RELEASE [--smoke] [--size S] ",
            "[--scenario NAME] [--renderer software|vulkan]"
        ),
        run: external::panel_blur::run,
    },
    Command {
        name: "bench-files-compress",
        help: concat!(
            "Files archive creation per format (needs bsdtar): ",
            "RELEASE [zip|tar.gz|tar.xz|tar]..."
        ),
        run: external::files_compress::run,
    },
    Command {
        name: "bench-archiver-peak",
        help: "internal: run an archiver and record its peak RSS: REPORT TOOL [ARGS...]",
        run: external::files_compress::peak,
    },
    Command {
        name: "bench-planes",
        help: "plane planner cost per frame, fullscreen and tiled: BIN_DIR [--smoke]",
        run: planes::run,
    },
    Command {
        name: "bench",
        help: concat!(
            "compositor latency and resource report: [quick|output-color|effects|capture] ",
            "[--area A] [--full] [--output F] [--software-only] [--release-dir D] ",
            "[--competitors]"
        ),
        run: stage::bench_command,
    },
    Command {
        name: "bench-stage2",
        help: concat!(
            "repeat-based stage 2 baselines: [--area A] [--full] [--smoke] [--only S] ",
            "[--size S] [--software-only|--gpu-dmabuf] [--output F] [--release-dir D]"
        ),
        run: stage::stage2_command,
    },
    Command {
        name: "bench-compare",
        help: concat!(
            "gate or round over saved Stage 2 runs: [--sandbox] gate|round BEFORE AFTER [--row L] ",
            "[--area A] [--release-dirs [--full] [--software-only] [--only S]]"
        ),
        run: compare::run,
    },
    Command {
        name: "bench-ab",
        help: concat!(
            "paired A/B area run of two release dirs: A B --area AREA [-n N] [--iterations N] ",
            "[--full] [--only S] [--report-dir D]"
        ),
        run: compare::run_ab,
    },
    Command {
        name: "bench-pixel-ledger",
        help: concat!(
            "gate: memory snapshot pixel gauges exist once at resident size: BIN_DIR ",
            "[--base DIR] [--modes sdr,hdr] [--scales 1,1.15]"
        ),
        run: ledger::run,
    },
    Command {
        name: "dmabuf-gpu",
        help: concat!(
            "dma-buf GPU copier flows and benches: ",
            "BIN_DIR [bench|tiled|smoke-tiled|profile|smoke-profile]"
        ),
        run: dmabuf_gpu::run,
    },
    Command {
        name: "bench-stress-ref",
        help: "stress a branch or commit in its Nix environment: REF [--runs N] [-- STRESS_ARGS...]",
        run: stress_ref::run,
    },
    Command {
        name: "bench-stress",
        help: concat!(
            "~100-window desktop at scale 1.15 with mouse focus, reorder, send and toggles; ",
            "lag, CPU and the profile report: BIN_DIR [--windows N] [--firefox N] [--files N] ",
            "[--terminals N] [--workspaces N] [--rounds N] [--size WxH] [--scale S] [--no-perf] ",
            "[--panel-services] [--out DIR]"
        ),
        run: stress::run,
    },
    Command {
        name: "bench-idle",
        help: concat!(
            "idle budget (memory, CPU, wakes) per case and owner-desktop scenario: ",
            "BIN_DIR [--only cases|desktop] [--seconds N] [--cases ..] [--scenarios ..] ",
            "[--modes ..] [--runs N] [--window S] [--write-limits] [--no-gate]"
        ),
        run: idle::run,
    },
    Command {
        name: "bench-driver",
        help: concat!(
            "wm-bench latency/resources driver (env WM_BENCH_EXE): latency --scenario S ",
            "--iterations N [--load] [--smoke] | resources; [--size WxH] [--output P]"
        ),
        run: driver::run,
    },
    Command {
        name: "bench-gpu",
        help: "effects-off quick rows with WM_BENCH_RENDERER: WM_BENCH_BINARY",
        run: umbrella::gpu_command,
    },
    Command {
        name: "share-real",
        help: concat!(
            "portal screen sharing against real PipeWire and xdg-desktop-portal: ",
            "BIN_DIR [--bench] | BIN_DIR --suite SIZE RENDERER COUNT"
        ),
        run: share::run,
    },
    Command {
        name: "bench-desktop-rows",
        help: "(internal) desktop report rows as JSON lines: BINARY [--quick] [--only S...]",
        run: report::rows_command,
    },
    Command {
        name: "bench-capture",
        help: concat!(
            "output/window capture copy cost: RELEASE_DIR [--smoke] [KIND ...] ",
            "[--ring|--gpu|--hdr|--locked|--per-output|--rotated|--portal-window]"
        ),
        run: capture_run::run,
    },
    Command {
        name: "bench-screenshot",
        help: "screenshot latency: BIN_DIR [repeats] | BIN_DIR --suite SIZE RENDERER COUNT",
        run: screenshot::run,
    },
    Command {
        name: "bench-cost-ranking",
        help: "(internal) cost ranking markdown: MACHINE_JSON --output F --label L [--competitors]",
        run: report::ranking_command,
    },
];

fn usage() -> ExitCode {
    eprintln!("usage: stilra-bench <command> [args]\n");

    for command in COMMANDS {
        eprintln!("  {:<18} {}", command.name, command.help);
    }

    ExitCode::from(2)
}

fn main() -> ExitCode {
    // Every command works with repo-relative paths.
    let _ = std::env::set_current_dir(common::repo::root());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((name, rest)) = args.split_first() else {
        return usage();
    };

    match COMMANDS.iter().find(|command| command.name == name) {
        Some(command) => (command.run)(rest),
        None => usage(),
    }
}
