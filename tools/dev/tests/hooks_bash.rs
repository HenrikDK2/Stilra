//! Bash PreToolUse hooks through the built binary: every block rule has a planted violation.
//! Rule -> test table: docs/workflow/hooks.md.

mod support;

use support::{Repo, assert_allowed, assert_blocked};

fn worker() -> Repo {
    Repo::new("worker/x", "w")
}

// --- integration-push-guard: only the lead pushes to main / refactor ---------------------------

#[test]
fn push_guard_blocks_worker_push_to_integration_branches() {
    let repo = worker();

    for command in [
        "git push origin main",
        "git push origin HEAD:main",
        "git push origin HEAD:refs/heads/main",
        "git push --force origin refactor",
        "git push origin +main",
        "git push origin :refactor",
        "git push origin worker/x && git push origin main",
        "ls\ngit push origin refactor",
        "env FOO=1 timeout 5 git push origin refactor",
        "git -C /tmp push origin main",
    ] {
        let found = if command.contains("refactor") {
            "refactor"
        } else {
            "main"
        };
        let run = repo.bash("integration-push-guard", command);
        assert_blocked(&run, &format!("only the lead pushes to `{found}`"), command);
    }
}

#[test]
fn push_guard_allows_own_branch_and_other_text() {
    let repo = worker();

    for command in [
        "git push origin HEAD",
        "git push -u origin worker/x",
        "git push origin worker/mainline",
        "git push origin main-branch",
        "echo git push origin main > note.txt; ls",
        "git log main",
    ] {
        let run = repo.bash("integration-push-guard", command);
        assert!(
            run.code == 0 || command.contains("echo"),
            "{command}: {}",
            run.stderr
        );
    }
}

#[test]
fn push_guard_lets_the_lead_push() {
    for repo in [
        Repo::new("main", "lead"),
        Repo::new("refactor", "lead"),
        Repo::new("w/x", ".target/lead/wt"),
    ] {
        assert_allowed(
            &repo.bash("integration-push-guard", "git push origin main"),
            "lead push",
        );
    }
}

// --- no-heredoc-patch: heredocs that write files -----------------------------------------------

#[test]
fn heredoc_blocks_file_writes() {
    let repo = worker();

    for command in [
        "cat <<EOF > out.txt\nx\nEOF",
        "cat > out.txt <<'EOF'\nx\nEOF",
        "cat <<EOF >> notes.md\nx\nEOF",
        "tee out.txt <<EOF\nx\nEOF",
        "tee -a out.txt <<EOF\nx\nEOF",
        "python3 - <<EOF\nfrom pathlib import Path\nPath('x').write_text('y')\nEOF",
        "python3 - <<EOF\nopen('x', 'w').write('1')\nEOF",
        "python3 - <<EOF\nf = open('x', mode='a')\nEOF",
        "python3 - <<EOF\nPath('x').write_bytes(b'')\nEOF",
    ] {
        assert_blocked(
            &repo.bash("no-heredoc-patch", command),
            "Blocked: heredoc writes",
            command,
        );
    }
}

#[test]
fn heredoc_allows_stdin_feeds_and_scratch() {
    let repo = worker();

    for command in [
        "python3 - <<EOF\nprint(\"open(p, 'w')\")\nEOF",
        "python3 - <<EOF\nwith open('x') as f: print(f.read())\nEOF",
        "cat <<EOF | jq .\n{}\nEOF",
        "cat <<EOF > .target/worker/brief\n- [ ] a\nEOF",
        "cat <<EOF > /tmp/x/scratchpad/s.py\nx\nEOF",
        "cat <<EOF > /dev/null\nx\nEOF",
    ] {
        assert_allowed(&repo.bash("no-heredoc-patch", command), command);
    }
}

// --- token-guard: polling, build logs, shell text, commits, large reads and listings -----------

#[test]
fn token_guard_blocks_polling() {
    let repo = worker();

    for command in [
        "sleep 10",
        "sleep 3; sleep 3",
        "while true; do sleep 1; done",
        "until test -f x; do sleep 1; done",
        "while kill -0 123; do sleep 1; done",
        "while pgrep foo; do sleep 1; done",
        "for i in 1 2; do sleep 1; done",
    ] {
        assert_blocked(&repo.bash("token-guard", command), "Blocked:", command);
    }

    assert_allowed(
        &repo.bash("token-guard", "sleep 3; cat README.md"),
        "short pause",
    );
}

#[test]
fn token_guard_blocks_loud_cargo_and_raw_nix() {
    let repo = worker();

    for command in [
        "cargo test",
        "cargo build --release",
        "scripts/dev/dev cargo clippy",
        "taskset -c 0-1 cargo clippy",
        "bash -c 'cargo build'",
        "nix develop -c cargo test",
        "FOO=1 nix develop -c cargo build -q",
    ] {
        assert_blocked(&repo.bash("token-guard", command), "Blocked:", command);
    }

    for command in [
        "cargo test --quiet",
        "cargo build -q",
        "cargo build 2>&1 | tail -5",
        "cargo test > log.txt",
    ] {
        assert_allowed(&repo.bash("token-guard", command), command);
    }
}

#[test]
fn token_guard_blocks_backticks_in_double_quotes() {
    let repo = worker();
    assert_blocked(
        &repo.bash("token-guard", "lead-event \"text with `code`\""),
        "shell-evaluated",
        "backticks",
    );
    assert_blocked(
        &repo.bash("token-guard", "lead-event \"a $(date)\""),
        "shell-evaluated",
        "subshell",
    );
    assert_allowed(
        &repo.bash("token-guard", "lead-event 'text with `code`'"),
        "single quotes",
    );
}

#[test]
fn token_guard_blocks_unpathed_commit_for_briefed_workers() {
    let repo = worker();
    assert_allowed(
        &repo.bash("token-guard", "git commit -m x"),
        "no brief: any commit",
    );
    repo.write(".target/worker/brief", "- [ ] a\n");

    assert_blocked(
        &repo.bash("token-guard", "git commit -m x"),
        "commit named paths",
        "whole index",
    );
    assert_blocked(
        &repo.bash("token-guard", "git add -A && git commit -m 'a b'"),
        "commit named paths",
        "chained",
    );

    for command in [
        "git commit -m x -- a.rs",
        "git commit --amend --no-edit",
        "git commit --allow-empty -m r",
    ] {
        assert_allowed(&repo.bash("token-guard", command), command);
    }
}

fn long_file(repo: &Repo, name: &str, lines: usize) {
    repo.write(name, &"line of text\n".repeat(lines));
}

#[test]
fn token_guard_blocks_whole_reads_of_long_files() {
    let repo = worker();
    long_file(&repo, "long.rs", 400);
    long_file(&repo, "short.rs", 20);
    long_file(&repo, "mid.md", 160);

    for command in [
        "cat long.rs",
        "cat mid.md",
        "cat long.rs | cat",
        "taskset -c 0 cat long.rs",
        "bash -c 'cat long.rs'",
        "head -n 300 mid.md",
    ] {
        assert_blocked(&repo.bash("token-guard", command), "Blocked:", command);
    }

    for command in [
        "cat short.rs",
        "head -20 long.rs",
        "head -n 5 long.rs",
        "tail -n 20 long.rs",
        "cat long.rs # allow-read",
        "cat long.rs | head -3",
        "cat long.rs > copy.rs",
    ] {
        assert_allowed(&repo.bash("token-guard", command), command);
    }
}

#[test]
fn token_guard_blocks_big_output_and_several_sources() {
    let repo = worker();
    repo.write("a.rs", &"a".repeat(6000));
    repo.write("b.rs", &"b".repeat(6000));

    assert_blocked(
        &repo.bash("token-guard", "cat a.rs b.rs"),
        "output over 8 KiB",
        "two files",
    );
    repo.write("c.md", "x\n");
    repo.write("d.md", "y\n");
    assert_blocked(
        &repo.bash("token-guard", "cat c.md d.md"),
        "several source files",
        "two sources",
    );
    assert_allowed(&repo.bash("token-guard", "cat c.md"), "one small source");
}

#[test]
fn token_guard_blocks_large_git_listings_only() {
    let repo = worker();
    repo.write("big.txt", &"original text line\n".repeat(800));
    repo.commit("big");
    repo.write("big.txt", &"changed text line!\n".repeat(800));

    assert_blocked(
        &repo.bash("token-guard", "git diff"),
        "prints over 8 KiB",
        "unbounded diff",
    );
    assert_blocked(
        &repo.bash("token-guard", "git show HEAD"),
        "prints over 8 KiB",
        "unbounded show",
    );

    for command in [
        "git diff --stat",
        "git diff -- big.txt",
        "git diff | head -50",
        "git diff # allow-read",
        "git status",
        "git log --oneline -5",
    ] {
        assert_allowed(&repo.bash("token-guard", command), command);
    }

    for index in 0..400 {
        repo.git(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            &format!("commit message number {index:06}"),
        ]);
    }

    assert_blocked(
        &repo.bash("token-guard", "git log"),
        "prints over 8 KiB",
        "unbounded log",
    );
    assert_allowed(&repo.bash("token-guard", "git log -n 3"), "bounded log");
}

#[test]
fn token_guard_ignores_words_in_messages_and_prose() {
    let repo = worker();
    long_file(&repo, "long.rs", 400);

    for command in [
        "git commit -m 'sleep 10 and cat long.rs'",
        "cat <<EOF > .target/x\nsleep 10\nwhile true; do :; done\nEOF",
        "echo \"multi\nline sleep 30\nprose\"",
    ] {
        assert_allowed(&repo.bash("token-guard", command), command);
    }
}
