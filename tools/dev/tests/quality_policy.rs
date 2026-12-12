//! Real CLI regressions for advisory crate size, hard file size and naming rules.

mod support;

use std::process::Command;
use support::Repo;

fn check(repo: &Repo, args: &[&str]) -> support::Run {
    let output = Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
        .args(args)
        .current_dir(&repo.dir)
        .output()
        .unwrap();

    support::Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

#[test]
fn crate_growth_is_advisory_but_file_limit_still_blocks() {
    let repo = Repo::new("worker/size", "size");

    for name in [
        "scripts/checks/crate-size-caps",
        "scripts/checks/error-result-baseline",
        "scripts/checks/line-limit-exempt",
        "libs/toolkit/image/tests/images/fixture.png",
        "packages/wm/wm-wallpaper/tests/images/fixture.png",
        "scripts/fixtures/demo-wallpaper.png",
    ] {
        repo.write(name, "");
    }

    // The guard rejects unused socket exceptions, even in a miniature workspace.
    repo.write(
        "packages/wm/wm-xwayland/src/server.rs",
        "fn listen(path: &str) { let _ = UnixListener::bind(path); }\n",
    );

    let body: String = (0..250)
        .map(|index| format!("const ITEM_{index}: usize = {index};\n"))
        .collect();

    for index in 0..101 {
        repo.write(&format!("tools/sample/src/part{index}.rs"), &body);
    }

    repo.commit("size fixtures");
    let run = check(&repo, &["check-guards"]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(run.stdout.contains("crate size advice: tools/sample"));
    assert_eq!(check(&repo, &["check-lines"]).code, 0);

    let oversized: String = (0..301)
        .map(|index| format!("const ITEM_{index}: usize = {index};\n"))
        .collect();
    repo.write("tools/sample/src/part0.rs", &oversized);

    let run = check(&repo, &["check-lines"]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("301 code lines"));
}

#[test]
fn quality_checks_names_without_rewriting_formatting() {
    let repo = Repo::new("worker/quality", "quality");
    let path = "tools/sample/src/lib.rs";
    let compact = "fn first() {\n}\nfn second() {\n    let x = 1; let y = 2;\n}\n";
    repo.write("scripts/checks/quality-baseline", "");
    repo.write(path, compact);
    repo.commit("quality fixtures");

    let run = check(&repo, &["check-quality", "--fix", path]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(
        std::fs::read_to_string(repo.dir.join(path)).unwrap(),
        compact
    );

    repo.write(path, "#[test]\nfn works() {}\n");
    let run = check(&repo, &["check-quality", path]);
    assert_ne!(run.code, 0);
    assert!(run.stderr.contains("vague-test-name"));
}
