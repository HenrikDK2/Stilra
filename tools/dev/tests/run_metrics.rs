//! Command measurement must preserve output, failures, signals and concurrent records.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};
use stilra_tool_common::json::Json;
use stilra_tool_common::testing::TempDir;

const RUN: &str = env!("CARGO_BIN_EXE_dev-fixture-run");

fn command(target: &Path, flags: &[&str], name: &str, program: &str) -> Command {
    let mut run = Command::new(RUN);
    run.env("CARGO_TARGET_DIR", target)
        .args(flags)
        .args([name, "--", "sh", "-c", program]);

    run
}

fn invoke(target: &Path, name: &str, program: &str, flags: &[&str]) -> Output {
    command(target, flags, name, program).output().unwrap()
}

fn rows(target: &Path) -> Vec<Json> {
    let text = std::fs::read_to_string(target.join("logs/command-metrics.jsonl")).unwrap();

    text.lines()
        .map(|line| Json::parse(line).unwrap())
        .collect()
}

fn exit_code(row: &Json) -> i64 {
    row.get("exit_code").as_f64().unwrap() as i64
}

fn wait_within(child: &mut Child, seconds: u64) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(seconds);

    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }

        assert!(Instant::now() < deadline, "run did not exit in {seconds}s");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn signal(child: &Child, name: &str) {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(status.success());
}

fn start_ready(
    target: &Path,
    name: &str,
    program: &str,
) -> (Child, BufReader<std::process::ChildStdout>) {
    wait_ready(&mut command(target, &["--tee"], name, program))
}

/// Start a `run --tee` command and wait for its child's first output line, `ready`.
fn wait_ready(run: &mut Command) -> (Child, BufReader<std::process::ChildStdout>) {
    let mut child = run
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!(line, "ready\n");

    (child, out)
}

#[test]
fn live_output_is_not_duplicated_and_failure_propagates() {
    let marker = "test result: ok. 1 passed; 0 failed; 0 ignored;";
    let dir = TempDir::new("stilra-metrics");
    let result = invoke(
        dir.path(),
        "failure",
        &format!("echo '{marker}'; exit 23"),
        &["--tee"],
    );

    assert_eq!(result.status.code(), Some(23), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout)
            .matches(marker)
            .count(),
        1
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("logs/failure.log")).unwrap(),
        format!("{marker}\n")
    );
    assert_eq!(exit_code(&rows(dir.path())[0]), 23);
}

#[test]
fn normal_digest_and_tail_remain_available() {
    let dir = TempDir::new("stilra-metrics");
    let result = invoke(
        dir.path(),
        "tail",
        "echo first; echo last",
        &["--tail", "1"],
    );
    let stdout = String::from_utf8_lossy(&result.stdout);

    assert_eq!(result.status.code(), Some(0), "{result:?}");
    assert!(
        stdout.contains("last\n") && !stdout.contains("first\n"),
        "{stdout}"
    );
    assert_eq!(exit_code(&rows(dir.path())[0]), 0);
}

#[test]
fn signals_and_launch_errors_are_not_successes() {
    let dir = TempDir::new("stilra-metrics");
    let result = invoke(dir.path(), "signal", "kill -TERM $$", &["--tee"]);
    assert_eq!(result.status.code(), Some(143), "{result:?}");

    let absent = dir.join("absent");
    let missing = Command::new(RUN)
        .env("CARGO_TARGET_DIR", dir.path())
        .args(["missing", "--"])
        .arg(absent)
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(127));

    let codes: Vec<i64> = rows(dir.path()).iter().map(exit_code).collect();
    assert_eq!(codes, [-15, 127]);
}

#[test]
fn parallel_records_are_complete_and_summarizable() {
    let dir = TempDir::new("stilra-metrics");
    let results: Vec<Output> = std::thread::scope(|scope| {
        let mut handles = Vec::new();

        for index in 0..8 {
            let target = dir.path();
            handles.push(scope.spawn(move || {
                invoke(target, &format!("child-{index}"), "echo ready", &["--tee"])
            }));
        }

        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    assert!(results.iter().all(|result| result.status.success()));

    let found = rows(dir.path());
    let mut phases: Vec<&str> = found
        .iter()
        .map(|row| row.get("phase").as_str().unwrap())
        .collect();
    phases.sort_unstable();
    let mut expected: Vec<String> = (0..8).map(|index| format!("child-{index}")).collect();
    expected.sort_unstable();
    assert_eq!(phases, expected);
    assert!(found.iter().all(|row| {
        row.get("wall_seconds").as_f64().unwrap() > 0.0
            && row.get("child_peak_rss_kib").as_f64().unwrap() > 0.0
    }));

    let summary = dir.join("summary.md");
    let result = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .arg("ci-summary")
        .arg(dir.join("logs/command-metrics.jsonl"))
        .env("GITHUB_STEP_SUMMARY", &summary)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(std::fs::read(&summary).unwrap(), result.stdout);
    assert!(String::from_utf8_lossy(&result.stdout).contains("not simultaneous aggregate memory"));
}

#[test]
fn closed_live_pipe_keeps_the_complete_log_and_child_status() {
    let dir = TempDir::new("stilra-metrics");
    let program = "head -c 262144 /dev/zero | tr '\\0' x; exit 23";
    let mut run = command(dir.path(), &["--tee"], "pipe", program);
    let mut child = run
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());

    assert_eq!(wait_within(&mut child, 10).code(), Some(23));
    let mut errors = Vec::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_end(&mut errors)
        .unwrap();
    assert!(errors.is_empty(), "{}", String::from_utf8_lossy(&errors));
    assert_eq!(
        std::fs::read(dir.join("logs/pipe.log")).unwrap(),
        vec![b'x'; 262_144]
    );
    assert_eq!(exit_code(&rows(dir.path())[0]), 23);
}

/// A grandchild that records the signal it receives; the parent shell waits for it.
///
/// The grandchild waits on a background `sleep` instead of running it in the foreground: a shell
/// defers a trap until the foreground command ends, so a signal arriving between `echo ready` and
/// the `sleep` starting would otherwise be held for the full 30 seconds. `wait` returns at once,
/// and the trap reaps the (SIGINT-ignoring, because asynchronous) sleep itself.
fn cancellable(marker: &Path) -> String {
    let marker = marker.display();

    format!(
        "trap 'exit 0' INT TERM; \
         (sleep 30 & nap=$!; \
          trap 'printf 2 > {marker}; kill $nap; exit 0' INT; \
          trap 'printf 15 > {marker}; kill $nap; exit 0' TERM; \
          echo ready; wait $nap) | {{ read line; sleep 30 & nap=$!; \
          trap 'kill $nap; exit 0' INT TERM; echo \"$line\"; wait $nap; }}"
    )
}

#[test]
fn cancellation_reaches_and_reaps_the_process_group() {
    for (name, number) in [("INT", 2), ("TERM", 15)] {
        let dir = TempDir::new("stilra-metrics");
        let marker = dir.join(format!("cancel-{name}"));
        let (mut child, _out) =
            start_ready(dir.path(), &format!("cancel-{name}"), &cancellable(&marker));

        signal(&child, name);
        let status = wait_within(&mut child, 10);

        assert_eq!(status.code(), Some(128 + number), "{name}");
        assert_eq!(
            std::fs::read_to_string(&marker).unwrap(),
            number.to_string()
        );
        assert_eq!(
            exit_code(rows(dir.path()).last().unwrap()),
            -i64::from(number)
        );
    }
}

#[test]
fn cancellation_escalates_when_the_child_ignores_termination() {
    let dir = TempDir::new("stilra-metrics");
    let mut run = command(
        dir.path(),
        &["--tee", "--grace", "200"],
        "ignored",
        "trap '' TERM; echo ready; sleep 30",
    );
    let (mut child, _out) = wait_ready(&mut run);

    signal(&child, "TERM");

    assert_eq!(wait_within(&mut child, 8).code(), Some(137));
    assert_eq!(exit_code(&rows(dir.path())[0]), -9);
}

#[test]
fn a_cancelled_child_has_five_seconds_to_end_unless_told_otherwise() {
    let result = Command::new(RUN).output().unwrap();

    assert_eq!(result.status.code(), Some(2));
    let usage = String::from_utf8_lossy(&result.stderr);
    assert!(usage.contains("[--grace MS]"), "{usage}");
    assert!(
        usage.contains("The grace is 5000 ms unless given."),
        "{usage}"
    );
}

#[test]
fn the_script_builds_the_wrapper_once_per_source_change() {
    let dir = TempDir::new("stilra-metrics");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/dev");
    let scripts = dir.join("checkout/tools/scripts/dev");
    std::fs::create_dir_all(scripts.join("lib")).unwrap();

    for name in ["run", "lib/run.rs", "lib/run_digest.rs"] {
        std::fs::copy(source.join(name), scripts.join(name)).unwrap();
    }

    // A compiler whose program prints how often it was built, and its arguments.
    let compiler = dir.join("rustc");
    let log = dir.join("builds");
    std::fs::write(
        &compiler,
        "#!/bin/sh\necho build >> \"$BUILDS\"\nwhile [ \"$1\" != -o ]; do shift; done\n\
         printf '#!/bin/sh\\necho %s \"$@\"\\n' $(wc -l < \"$BUILDS\") > \"$2\"\nchmod +x \"$2\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&compiler, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap()
    );
    let run = || {
        let output = Command::new(scripts.join("run"))
            .args(["name", "--", "true"])
            .env("PATH", &path)
            .env("BUILDS", &log)
            .env("XDG_CACHE_HOME", dir.join("cache"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };

    assert_eq!(run(), "1 name -- true\n");
    assert_eq!(run(), "1 name -- true\n");

    let later = std::time::SystemTime::now() + Duration::from_secs(10);
    let changed = std::fs::File::options()
        .write(true)
        .open(scripts.join("lib/run_digest.rs"))
        .unwrap();
    changed.set_modified(later).unwrap();
    assert_eq!(run(), "2 name -- true\n");
}
