use super::*;

#[test]
fn literal_arguments_pass_through_and_env_executes_the_git_wrapper() -> Outcome {
    let dir = Dir::new("literal-commands")?;
    let script = "printf '%s\\n' \"$@\"";
    assert_eq!(
        dir.run(&["sh", "-c", script, "sh", "git", "diff", "cargo", "fmt"])?
            .0,
        0
    );
    assert_eq!(
        std::fs::read_to_string(&dir.logs()?[0])?,
        "git\ndiff\ncargo\nfmt\n"
    );
    let (code, text) = dir.run(&["env", "MODE=test", "git", "status"])?;
    assert_eq!(code, 0);
    assert!(text.starts_with("## "), "{text}");
    Ok(())
}

#[test]
fn a_held_log_survives_pruning_and_preserves_the_exit_code() -> Outcome {
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let dir = Dir::new("active-log")?;
    let mut held = Command::new(env!("CARGO_BIN_EXE_run"))
        .args([
            "sh",
            "-c",
            "echo started; touch ready; read -r release || :; echo finished; exit 19",
        ])
        .current_dir(dir.0.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !dir.0.path().join("ready").exists() {
        if Instant::now() >= deadline {
            drop(held.stdin.take());
            held.wait()?;
            return Err("held command did not start".into());
        }

        std::thread::sleep(Duration::from_millis(5));
    }

    let active = dir.logs()?.remove(0);
    // Future ages force the held log below every pruning threshold.
    for index in 0..31 {
        std::fs::write(
            active.with_file_name(format!("9999999999999-{index}.log")),
            "old",
        )?;
    }

    let other = dir.run(&["true"]);
    drop(held.stdin.take());
    let result = held.wait_with_output()?;
    assert_eq!(other?.0, 0);
    assert_eq!(result.status.code(), Some(19), "{result:?}");
    assert_eq!(std::fs::read_to_string(active)?, "started\nfinished\n");
    Ok(())
}

#[test]
fn megabyte_lines_are_clipped_and_the_full_log_survives() -> Outcome {
    let dir = Dir::new("large-diagnostic")?;
    let raw = format!("ignored\nerror: {}\n\n", "α".repeat(900_000));
    let cargo = dir.program("cargo", &raw, 101)?;
    let (code, text) = dir.run(&[&cargo, "check"])?;
    assert_eq!(code, 101);
    assert!(text.len() < 6200, "{} bytes", text.len());
    assert!(text.contains("error: α") && text.contains('…'), "{text}");
    assert_eq!(std::fs::read_to_string(&dir.logs()?[0])?, raw);
    Ok(())
}
