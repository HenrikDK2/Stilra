//! Regressions for cached formatter and Files runtime inputs.

use super::*;

#[test]
fn formatting_checks_a_same_size_edit_with_its_old_timestamp() {
    let repo = crate::support::Repo::new("main", "fmt-identity");
    repo.write("src/lib.rs", "well");
    repo.commit("initial source");
    fs::create_dir_all(repo.dir.join(".target/bin")).unwrap();
    executable(
        &repo.dir.join(".target/bin/rustfmt"),
        "#!/bin/sh\nfor path in \"$@\"; do if [ -f \"$path\" ] && [ \"$(cat \"$path\")\" = 'bad!' ]; then exit 23; fi; done\n",
    );

    let run = || {
        let path = std::env::join_paths(
            std::iter::once(repo.dir.join(".target/bin"))
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .arg("fmt-check")
            .current_dir(&repo.dir)
            .env("CARGO_TARGET_DIR", repo.dir.join(".target"))
            .env("PATH", path)
            .output()
            .unwrap()
    };
    let first = run();
    assert!(first.status.success(), "{first:?}");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(repo.dir.join("src/lib.rs"))
        .unwrap();
    let before = file.metadata().unwrap().modified().unwrap();
    repo.write("src/lib.rs", "bad!");
    file.set_modified(before).unwrap();
    assert!(!run().status.success());
}

#[test]
fn files_runtime_keys_distinguish_binary_edits_and_retain_the_last_good_link() {
    let repo = crate::support::Repo::new("main", "runtime-keys");
    repo.write("flake.nix", "{}");
    repo.write("flake.lock", "{}");
    repo.write("nix/build.nix", "{}");
    let file = repo.dir.join("asset.bin");
    fs::write(&file, b"\0aaa").unwrap();
    repo.commit("runtime inputs");
    fs::create_dir_all(repo.dir.join(".target/bin")).unwrap();
    executable(
        &repo.dir.join(".target/bin/nix"),
        "#!/bin/sh\nset -eu\nif [ -f .target/fail ]; then ln -s \"$PWD/.target/output\" \"$3\"; exit 23; fi\nprintf 'ran\\n' >> .target/nix-calls\nln -s \"$PWD/.target/output\" \"$3\"\n",
    );
    repo.write(".target/output", "runtime fixture");
    let run = || {
        let path = std::env::join_paths(
            std::iter::once(repo.dir.join(".target/bin"))
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .args(["nix-out", "files-runtime"])
            .current_dir(&repo.dir)
            .env("PATH", path)
            .output()
            .unwrap()
    };
    for bytes in [b"\0bbb", b"\0ccc"] {
        fs::write(&file, bytes).unwrap();
        let output = run();
        assert!(output.status.success(), "{output:?}");
    }

    assert_eq!(
        fs::read_to_string(repo.dir.join(".target/nix-calls"))
            .unwrap()
            .lines()
            .count(),
        2
    );

    let links = repo.dir.join(".target/dev-env/nix-out");
    let saved = || {
        fs::read_dir(&links)
            .unwrap()
            .map(Result::unwrap)
            .map(|entry| entry.path())
            .filter(|path| path.is_symlink())
            .collect::<Vec<_>>()
    };
    let good = saved();
    assert_eq!(good.len(), 1);
    fs::write(file, b"\0ddd").unwrap();
    repo.write(".target/fail", "");
    assert!(!run().status.success());
    assert_eq!(saved(), good);
}

#[test]
fn pass_cache_changes_when_the_tool_executable_bytes_change() {
    use std::io::Write;
    let repo = crate::support::Repo::new("main", "check-tool-identity");
    repo.write("tools/scripts/checks/baselines/line-limit-exempt", "");
    repo.write("libs/example/lib.rs", "fn sample() {}");
    repo.commit("checked source");
    let exe = repo.dir.join(".target/checker");
    fs::create_dir_all(exe.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_stilra-dev"), &exe).unwrap();

    let run = || {
        let output = Command::new(&exe)
            .arg("check-lines")
            .current_dir(&repo.dir)
            .env("STILRA_CHECK_CACHE", "1")
            .env("STILRA_CHECK_CACHE_DIR", repo.dir.join(".target/cache"))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(!run().contains("cached"));
    assert!(run().contains("cached"));

    let mut executable = fs::OpenOptions::new().append(true).open(&exe).unwrap();
    executable.write_all(b"fixture build identity").unwrap();
    drop(executable);
    assert!(!run().contains("cached"));
}
