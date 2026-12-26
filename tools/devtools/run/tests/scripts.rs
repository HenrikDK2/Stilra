mod scratch;

use scratch::Scratch;
use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::process::Command;

type Outcome = Result<(), Box<dyn std::error::Error>>;

#[test]
fn advisory_wrapper_keeps_real_freshness_and_propagates_fetch_failure() -> Outcome {
    let dir = Scratch::new("advisory-fetch")?;
    let root = dir.path();
    let folder = root.join("tools/devtools");
    fs::create_dir_all(&folder)?;
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../refresh-advisories"),
        folder.join("refresh-advisories"),
    )?;
    let wrapper = folder.join("dev-env");
    fs::write(
        &wrapper,
        concat!(
            "#!/bin/sh\n",
            "[ \"$1 $2 $5 $6\" = 'cargo deny fetch db' ] || exit 91\n",
            "[ \"$GIT_CONFIG_VALUE_0\" = https://github.com/rustsec/advisory-db ] || exit 92\n",
            "exit \"$RESULT\"\n",
        ),
    )?;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))?;

    let cargo = root.join("cargo");
    let other = cargo.join("advisory-dbs/unrelated/.git");
    fs::create_dir_all(&other)?;
    let refresh = |code: &str| {
        Command::new(folder.join("refresh-advisories"))
            .env("CARGO_HOME", &cargo)
            .env("RESULT", code)
            .output()
    };
    assert!(refresh("0")?.status.success());
    assert!(!other.join("FETCH_HEAD").exists());
    assert_eq!(refresh("33")?.status.code(), Some(33));
    Ok(())
}

#[test]
fn measure_uses_allowed_cpu_ids_and_accepts_an_override() -> Outcome {
    let dir = Scratch::new("affinity")?;
    let status = fs::read_to_string("/proc/self/status")?;
    let allowed = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:"))
        .unwrap();
    let cpus: Vec<usize> = allowed
        .trim()
        .split(',')
        .flat_map(|range| {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            first.parse::<usize>().unwrap()..=last.parse::<usize>().unwrap()
        })
        .collect();
    let first = cpus.first().unwrap().to_string();
    let last = cpus.last().unwrap().to_string();
    let sparse = if first == last {
        first.clone()
    } else {
        format!("{first},{last}")
    };

    let measure = Path::new(env!("CARGO_MANIFEST_DIR")).join("../measure");
    let invoke = |override_cores: Option<&str>| {
        let mut command = Command::new("taskset");
        command
            .args(["-c", &sparse])
            .arg(&measure)
            .args([
                "awk",
                "$1 == \"Cpus_allowed_list:\" {print $2}",
                "/proc/self/status",
            ])
            .env("MEASURE_LOCK", dir.path().join("measure.lock"))
            .env_remove("MEASURE_CORES");
        if let Some(override_cores) = override_cores {
            command.env("MEASURE_CORES", override_cores);
        }
        command.output()
    };
    let default = invoke(None)?;
    assert!(default.status.success(), "{default:?}");
    let expected = if cpus.last().unwrap() - cpus.first().unwrap() == 1 {
        format!("{first}-{last}")
    } else {
        sparse.clone()
    };

    assert_eq!(String::from_utf8_lossy(&default.stdout).trim(), expected);
    let explicit = invoke(Some(&last))?;
    assert!(explicit.status.success(), "{explicit:?}");
    assert_eq!(String::from_utf8_lossy(&explicit.stdout).trim(), last);
    Ok(())
}
