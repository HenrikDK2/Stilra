//! `gate --full`: after the normal gate, the full-only tier-2 journeys, then `vm-test`, one stage
//! at a time (the VM wants the whole host). A `vm-test` that ran reduced (no `/dev/kvm`) passes
//! with a REDUCED note that the summary repeats in its tail, so it never reads as a full pass.

use std::path::Path;

pub const REDUCED_MARK: &str = "vm-test REDUCED";

/// The stages that follow a green normal gate, in order.
pub fn stages() -> Vec<(&'static str, Vec<String>)> {
    let just = |args: &[&str]| ["just"].iter().chain(args).map(|a| a.to_string()).collect();

    vec![
        ("journey-full", just(&["journey", "--full-only"])),
        ("vm-test", just(&["vm-test"])),
    ]
}

/// The REDUCED line a vm-test log carries, trimmed; None for a full run.
pub fn reduced_line(log: &Path) -> Option<String> {
    let text = std::fs::read(log).ok()?;
    let text = String::from_utf8_lossy(&text);
    let line = text.lines().find(|line| line.contains(REDUCED_MARK))?;

    Some(line[line.find(REDUCED_MARK)?..].trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_stages_run_journeys_then_vm_test() {
        let stages = stages();
        let names: Vec<&str> = stages.iter().map(|(name, _)| *name).collect();

        assert_eq!(names, ["journey-full", "vm-test"]);
        assert_eq!(stages[0].1, ["just", "journey", "--full-only"]);
    }

    #[test]
    fn reduced_line_is_found_only_when_the_vm_ran_reduced() {
        let dir = std::env::temp_dir().join(format!("stilra-dev-full-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (reduced, full) = (dir.join("r.log"), dir.join("f.log"));
        std::fs::write(
            &reduced,
            "boot\n(0.1 s) vm-test REDUCED (no /dev/kvm): only the boot proof ran\n",
        )
        .unwrap();
        std::fs::write(&full, "boot\nall subtests passed\n").unwrap();

        assert_eq!(
            reduced_line(&reduced).as_deref(),
            Some("vm-test REDUCED (no /dev/kvm): only the boot proof ran")
        );
        assert_eq!(reduced_line(&full), None);
    }
}
