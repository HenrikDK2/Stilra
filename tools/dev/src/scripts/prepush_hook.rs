//! `install-prepush-hook [--uninstall]`: opt-in git pre-push hook running `just prepush`.
//! Worktrees share the hook; it runs in the worktree being pushed.

use crate::common::{Result, finish, process, repo};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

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

fn install(hook: &Path, uninstall: bool) -> Result<()> {
    let error = |e| format!("{}: {e}", hook.display());
    let state = match std::fs::symlink_metadata(hook) {
        Ok(meta) if meta.is_file() => Some(std::fs::read(hook).map_err(error)? == HOOK.as_bytes()),
        Ok(_) => Some(false),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(failure) => return Err(error(failure)),
    };

    match (uninstall, state) {
        (true, Some(true)) => {
            std::fs::remove_file(hook).map_err(error)?;
            println!("removed {}", hook.display());
        }
        (true, _) | (false, Some(true)) => {}
        (false, Some(false)) => {
            return Err(format!(
                "refusing to overwrite existing hook: {}",
                hook.display()
            ));
        }
        (false, None) => {
            let parent = hook.parent().unwrap_or(Path::new("."));
            std::fs::create_dir_all(parent).map_err(error)?;
            let scratch =
                crate::common::persist::Scratch::new(parent, ".pre-push").map_err(error)?;
            let staged = scratch.path().join("hook");
            let mut file = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o755)
                .open(&staged)
                .map_err(error)?;
            file.write_all(HOOK.as_bytes()).map_err(error)?;
            file.sync_all().map_err(error)?;
            std::fs::hard_link(&staged, hook).map_err(error)?;
            println!("installed {}", hook.display());
        }
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    let uninstall = match args {
        [] => false,
        [flag] if flag == "--uninstall" => true,
        _ => return finish(Err("usage: install-prepush-hook [--uninstall]".into())),
    };
    finish(hook_path().and_then(|path| install(&path, uninstall)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::TempDir;

    #[test]
    fn setup_and_removal_preserve_a_locally_extended_hook() {
        let temp = TempDir::new("prepush-hook");
        let hook = temp.join("pre-push");
        install(&hook, false).unwrap();
        let custom = format!("{HOOK}\n# local hook extension\n");
        std::fs::write(&hook, &custom).unwrap();
        assert!(install(&hook, false).is_err());
        install(&hook, true).unwrap();
        assert_eq!(std::fs::read_to_string(hook).unwrap(), custom);
    }
}
