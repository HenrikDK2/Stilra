//! Stand-in for the selected revision's expensive build and desktop recipe.
use std::fmt::Write as _;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_default()
}

fn umask() -> String {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let line = status
        .lines()
        .find_map(|l| l.strip_prefix("Umask:"))
        .unwrap();
    format!("{}\n", line.trim())
}

/// Run a tool in the current directory; a failure ends the recipe with its status.
fn tool(program: &str, args: &[&str], stdout: Stdio) -> std::process::ExitStatus {
    Command::new(program)
        .args(args)
        .stdout(stdout)
        .status()
        .unwrap_or_else(|e| panic!("{program}: {e}"))
}

fn must(program: &str, args: &[&str]) {
    let status = tool(program, args, Stdio::inherit());
    if !status.success() {
        exit(status.code().unwrap_or(1));
    }
}

fn git_out(args: &[&str]) -> String {
    let out = Command::new("git").args(args).output().unwrap();
    String::from_utf8(out.stdout).unwrap()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(args.first().map(String::as_str), Some("bench-stress"));
    let profile = env("STRESS_REF_EXPECT_PROFILE");
    let profile = if profile.is_empty() {
        "release"
    } else {
        &profile
    };

    assert!(env("CARGO_TARGET_DIR") == ".target" && env("STILRA_BENCH_PROFILE") == profile);
    assert_eq!(umask(), "0077\n");
    let fixture = PathBuf::from(env("STRESS_REF_FIXTURE"));
    fs::create_dir_all(fixture.join("calls")).unwrap();
    let count_file = fixture.join("calls/count");
    let count: u32 = fs::read_to_string(&count_file)
        .map(|s| s.trim().parse().unwrap())
        .unwrap_or(0)
        + 1;
    fs::write(&count_file, format!("{count}\n")).unwrap();
    let call = fixture.join(format!("calls/{count:03}"));
    fs::create_dir_all(&call).unwrap();
    fs::write(call.join("argv"), args.join("\0") + "\0").unwrap();
    let cwd = std::env::current_dir().unwrap();
    fs::write(call.join("cwd"), format!("{}\n", cwd.display())).unwrap();
    fs::write(call.join("umask"), umask()).unwrap();
    let revision = git_out(&["rev-parse", "HEAD"]).trim().to_owned();
    fs::write(call.join("revision"), format!("{revision}\n")).unwrap();
    fs::write(
        call.join("worktrees"),
        git_out(&["worktree", "list", "--porcelain"]),
    )
    .unwrap();
    fs::write(call.join("source"), fs::read("source.txt").unwrap()).unwrap();
    verify_worktree(count);
    println!("run {count} stdout revision={revision}");
    eprintln!("run {count} stderr");
    wait_for_build(count);

    let artifact = Path::new(".target/release/fixture-artifact");
    if let Ok(old) = fs::read(artifact) {
        fs::write(call.join("reused-artifact"), old).unwrap();
    }

    fs::create_dir_all(".target/release").unwrap();
    fs::write(artifact, format!("{revision}\n")).unwrap();
    let case = env("STRESS_REF_CARGO_CASE");
    if !case.is_empty() {
        cargo_case(&case, count, &call);
    }

    let last = args.last().unwrap();
    assert!(
        args.len() >= 2
            && args[args.len() - 2] == "--out"
            && last.starts_with(".target/stress/run-")
    );
    if env("STRESS_REF_EMPTY_CAPTURE") == count.to_string() {
        fs::create_dir_all(last).unwrap();
        return;
    }

    write_capture(&fixture, count, &revision, last);
    if env("STRESS_REF_BATCH_METRICS") == "yes" {
        write_batch_metrics(Path::new(last).join("profile").as_path());
    }

    if env("STRESS_REF_FAIL_RUN") == count.to_string() {
        fs::write(
            Path::new(last).join("failure.txt"),
            format!("failed run {count} diagnostics\n"),
        )
        .unwrap();
        eprintln!("stress workload failed in run {count}");
        exit(23);
    }

    if count == 1 {
        match env("STRESS_REF_MUTATE").as_str() {
            "source" => fs::write("source.txt", "modified source\n").unwrap(),
            "revision" => must("git", &["reset", "--hard", &env("STRESS_REF_ADVANCE_TO")]),
            _ => {}
        }
    }
}

fn write_capture(fixture: &Path, count: u32, revision: &str, last: &str) {
    let profile = Path::new(last).join("profile");
    fs::create_dir_all(profile.join(".hidden")).unwrap();
    fs::create_dir_all(".target/logs").unwrap();
    fs::write(
        profile.join("report.md"),
        format!("capture for run {count}\n"),
    )
    .unwrap();
    fs::write(
        profile.join("report.json"),
        format!("{{\"revision\":\"{revision}\",\"run\":{count}}}\n"),
    )
    .unwrap();
    fs::write(
        profile.join("trace.json"),
        format!("trace for run {count}\n"),
    )
    .unwrap();
    fs::write(
        profile.join(".hidden/samples"),
        format!("hidden evidence {count}\n"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        fixture.join("outside-secret.txt"),
        profile.join("external-link"),
    )
    .unwrap();
    let mut log = format!("harness-first-{count}\n");
    for row in 1..=400 {
        let _ = writeln!(log, "run-{count} log-{row}");
    }
    let _ = writeln!(log, "harness-last-{count}");
    fs::write(".target/logs/bench-stress.log", log).unwrap();
    fs::write(
        ".target/logs/wm.log",
        format!("diagnostic for run {count}\n"),
    )
    .unwrap();
}

fn write_batch_metrics(profile: &Path) {
    fs::write(
        profile.join("stress.phases.json"),
        r#"{"phases":[{"name":"spawn","start_ns":1,"end_ns":2}]}"#,
    )
    .unwrap();
    fs::write(profile.join("frames.jsonl"), "").unwrap();
    fs::write(
        profile.join("stress.md"),
        concat!(
            "| phase | wall s | wm CPU s | PSS MiB | p95 |\n|---|---:|---:|---:|---:|\n",
            "| spawn | 1 | 2 | 10 | 3 |\n\n",
            "| phase | process | CPU s | wakeups/s |\n|---|---|---:|---:|\n",
            "| spawn | panel | 1 | 2 |\n"
        ),
    )
    .unwrap();
    fs::write(
        profile.join("profiler.json"),
        r#"{"opt_switches":[
        {"name":"demo","file":"packages/stilra-wm/x.rs","on":true,"hits":3}
    ]}"#,
    )
    .unwrap();
}

fn cargo_case(case: &str, count: u32, call: &Path) {
    let mut build = Command::new("cargo");
    build
        .env("STRESS_BUILD_VALUE", "initial")
        .env("RUSTFLAGS", "")
        .args([
            "build",
            "--quiet",
            "--locked",
            "--release",
            "--message-format=json",
        ]);
    let input = Path::new(".target/build-input");
    if !input.exists() {
        fs::write(input, "initial").unwrap();
    }
    if count > 1 {
        match case {
            "environment" => drop(build.env("STRESS_BUILD_VALUE", "changed")),
            "flags" => drop(build.env("RUSTFLAGS", "--cfg stress_fixture_flag")),
            "features" => drop(build.args(["--features", "extra"])),
            "build-input" => fs::write(input, "changed").unwrap(),
            "missing" => fs::remove_file(".target/release/stress-fixture").unwrap(),
            "corrupt" => fs::write(".target/release/stress-fixture", "corrupted").unwrap(),
            _ => {}
        }
    }
    let jsonl = fs::File::create(call.join("cargo.jsonl")).unwrap();
    let status = build.stdout(jsonl).status().unwrap();
    if !status.success() {
        exit(status.code().unwrap_or(1));
    }
    let out = Command::new(".target/release/stress-fixture")
        .output()
        .unwrap();
    if !out.status.success() {
        exit(out.status.code().unwrap_or(1));
    }
    fs::File::create(call.join("cargo-output"))
        .unwrap()
        .write_all(&out.stdout)
        .unwrap();
}

fn verify_worktree(count: u32) {
    must("git", &["diff", "--exit-code"]);
    must("git", &["diff", "--cached", "--exit-code"]);
    if tool("git", &["symbolic-ref", "-q", "HEAD"], Stdio::inherit()).success() {
        eprintln!("fixture expected a detached worktree");
        exit(90);
    }

    if count == 1 && !env("STRESS_REF_MOVE_ORIGIN").is_empty() {
        let git_dir = format!("--git-dir={}", env("STRESS_REF_ORIGIN"));
        must(
            "git",
            &[
                &git_dir,
                "update-ref",
                "refs/heads/topic/stress",
                &env("STRESS_REF_ADVANCE_TO"),
            ],
        );
    }
}

fn wait_for_build(count: u32) {
    if env("STRESS_REF_FAIL_BUILD") == count.to_string() {
        eprintln!("build failed before producing captures");
        exit(43);
    }

    if let Some(hold) = std::env::var_os("STRESS_REF_HOLD_FILE") {
        let hold = Path::new(&hold);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while hold.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "test did not release its run"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
