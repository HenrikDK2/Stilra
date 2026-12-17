//! `install-prepush-hook [--uninstall]`: opt-in git pre-push hook running `just prepush`.
//! Worktrees share the hook; it runs in the worktree being pushed.

use crate::common::{Result, finish, process, repo};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::ExitCode;

const MARKER: &str = "# stilra-prepush";
const HOOK: &str = "#!/usr/bin/env bash\n\
# stilra-prepush: installed by tools/scripts/dev/stilra-dev install-prepush-hook\n\
cd \"$(git rev-parse --show-toplevel)\" && exec just prepush\n";

fn hook_path() -> Result<PathBuf> {
    let root = repo::root().display().to_string();
    let out = process::stdout(
        "git",
        &[
            "-C",
            &root,
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "hooks",
        ],
    )?;

    Ok(PathBuf::from(String::from_utf8_lossy(&out).trim_end()).join("pre-push"))
}

fn ours(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| text.contains(MARKER))
}

fn install(uninstall: bool) -> Result<()> {
    let hook = hook_path()?;

    if uninstall {
        if hook.is_file() && ours(&hook) {
            std::fs::remove_file(&hook).map_err(|e| e.to_string())?;
            println!("removed {}", hook.display());
        }

        return Ok(());
    }

    if hook.exists() && !ours(&hook) {
        return Err(format!(
            "refusing to overwrite existing hook: {}",
            hook.display()
        ));
    }

    if let Some(parent) = hook.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    std::fs::write(&hook, HOOK).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    println!("installed {}", hook.display());

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(install(
        args.first().is_some_and(|arg| arg == "--uninstall"),
    ))
}
