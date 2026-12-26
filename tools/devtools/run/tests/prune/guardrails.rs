use super::*;

#[test]
fn prune_keeps_linked_targets_and_only_matches_exact_branch_names() -> Outcome {
    let repo = Repo::new("linked-targets")?;
    let ahead = repo.tree("demo.v1", true)?;
    git(&repo.0, &["branch", "demoXv1"])?;
    let external = repo.0.join("external");
    std::fs::create_dir_all(external.join("debug"))?;
    std::fs::write(external.join("debug/keep"), "evidence")?;
    age(&ahead)?;
    std::fs::remove_dir_all(ahead.join("target"))?;
    for name in ["target", ".target"] {
        std::os::unix::fs::symlink(&external, ahead.join(name))?;
    }

    let (code, output) = repo.prune(&["--yes"])?;
    assert_eq!(code, 0, "{output}");
    assert_eq!(
        std::fs::read_to_string(external.join("debug/keep"))?,
        "evidence"
    );
    assert!(ahead.join("target").is_symlink() && ahead.join(".target").is_symlink());

    std::fs::remove_file(ahead.join("target"))?;
    std::fs::remove_file(ahead.join(".target"))?;
    std::fs::create_dir_all(ahead.join("target/debug"))?;
    age(&ahead)?;
    let (code, output) = repo.prune(&["--yes"])?;
    assert_eq!(code, 0, "{output}");
    assert!(
        ahead.exists() && !ahead.join("target/debug").exists(),
        "{output}"
    );
    Ok(())
}

#[test]
fn a_partial_git_worktree_list_never_trims() -> Outcome {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new("partial-list")?;
    let tree = repo.tree("ahead", true)?;
    age(&tree)?;
    let bin = repo.0.join("bin");
    std::fs::create_dir(&bin)?;
    let git = bin.join("git");
    std::fs::write(
        &git,
        concat!(
            "#!/bin/sh\nexport PATH=${PATH#*:}\n",
            "git \"$@\" || exit $?\n",
            "if [ \"$3\" = worktree ] && [ \"$4\" = list ]; then exit 7; fi\n",
        ),
    )?;
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755))?;

    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))?;
    let (code, output) = repo.prune_with(&["--yes"], |command| {
        command.env("PATH", path);
    })?;
    assert_ne!(code, 0, "{output}");
    assert!(
        tree.join("target/debug/incremental/blob").exists(),
        "{output}"
    );
    Ok(())
}
