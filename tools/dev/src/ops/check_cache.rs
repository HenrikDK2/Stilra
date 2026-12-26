//! Content keys for suites that passed `check` on main (port of check_gate_cache.py).

use super::cache_files::{Stamp, add_external, add_files, stamp, suite_environment};
use super::gate_cache::uname;
use super::util::uid;
use crate::common::json::Json;
use crate::common::sha256::Sha256;
use std::path::{Path, PathBuf};
use std::process::Command;

const SUITE_OUTPUTS: [&str; 5] = [
    "WM_FLOW_TIMINGS",
    "WM_FLOW_PHASES",
    "OSD_FRAME_DIR",
    "PANEL_SHOTS_DIR",
    "PICKER_DUMP",
];

pub struct Key {
    suite: String,
    digest: String,
    stamps: Vec<(PathBuf, Stamp)>,
}

fn git(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;

    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(format!("git {args:?} failed"))
    }
}

#[derive(Debug, PartialEq)]
struct Inputs {
    paths: Vec<PathBuf>,
    links: Vec<Vec<u8>>,
}

/// Submodules are not regular files. A clean checkout's index pins their contents.
fn tracked_inputs(listing: &[u8]) -> Result<Inputs, String> {
    let mut inputs = Inputs {
        paths: Vec::new(),
        links: Vec::new(),
    };
    for entry in listing.split(|&b| b == 0).filter(|p| !p.is_empty()) {
        let tab = entry
            .iter()
            .position(|&b| b == b'\t')
            .ok_or("invalid git index entry")?;
        if entry.starts_with(b"160000 ") {
            inputs.links.push(entry.to_vec());
        } else {
            inputs.paths.push(PathBuf::from(
                String::from_utf8_lossy(&entry[tab + 1..]).into_owned(),
            ));
        }
    }
    Ok(inputs)
}

/// Tracked files when HEAD is `main` and the tree is clean.
fn main_inputs() -> Result<Option<Inputs>, String> {
    if git(&["symbolic-ref", "-q", "HEAD"])?.trim_ascii() != b"refs/heads/main" {
        return Ok(None);
    }

    if !git(&["status", "--porcelain", "--untracked-files=normal"])?.is_empty() {
        return Ok(None);
    }

    tracked_inputs(&git(&["ls-files", "--stage", "-z"])?).map(Some)
}

/// Test binaries named by `cargo --message-format=json` output.
pub fn test_artifacts(messages: &[u8]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();

    for line in String::from_utf8_lossy(messages).lines() {
        let record = Json::parse(line)?;

        if record.get("reason").as_str() != Some("compiler-artifact") {
            continue;
        }

        for name in record
            .get("filenames")
            .items()
            .iter()
            .filter_map(Json::as_str)
        {
            let suffix = Path::new(name).extension().and_then(|e| e.to_str());

            if !matches!(suffix, Some("d" | "rmeta")) {
                found.push(PathBuf::from(name));
            }
        }
    }

    Ok(found)
}

pub struct PassedSuites {
    directory: PathBuf,
    pending: Vec<Key>,
    /// Hit or miss per suite, reported by the gate in its summary line.
    pub outcomes: Vec<String>,
    inputs: Option<Inputs>,
    base: Option<Sha256>,
}

impl PassedSuites {
    pub fn new(target: &Path, enabled: bool) -> PassedSuites {
        let blocked = SUITE_OUTPUTS
            .iter()
            .any(|n| std::env::var(n).is_ok_and(|v| !v.is_empty()));
        let inputs = if enabled && !blocked {
            main_inputs().ok().flatten()
        } else {
            None
        };
        let mut suites = PassedSuites {
            directory: target.join(".stilra-check-passed"),
            pending: Vec::new(),
            outcomes: Vec::new(),
            inputs,
            base: None,
        };

        suites.base = suites.snapshot();

        suites
    }

    pub fn enabled(&self) -> bool {
        self.base.is_some()
    }

    fn snapshot(&self) -> Option<Sha256> {
        let inputs = self.inputs.as_ref()?;
        let mut digest = Sha256::default();

        for (name, value) in suite_environment() {
            digest.update(format!("{name}={value}\0").as_bytes());
        }

        digest.update(format!("{}|{}", uname(), uid()).as_bytes());
        digest.update(
            std::env::current_dir()
                .unwrap_or_default()
                .as_os_str()
                .as_encoded_bytes(),
        );
        for entry in &inputs.links {
            digest.update(entry);
            digest.update(&[0]);
        }
        let hashed = add_external(&mut digest)
            .and_then(|()| add_files(&mut digest, &inputs.paths).map(|_| ()));

        match hashed {
            Ok(()) => Some(digest),
            Err(error) => {
                eprintln!("check cache unavailable: {error}");
                None
            }
        }
    }

    pub fn key(&self, suite: &str, cpus: &[usize], files: &[PathBuf]) -> Option<Key> {
        let mut digest = self.base.clone()?;

        if files.is_empty() {
            return None;
        }

        let mut sorted = cpus.to_vec();
        sorted.sort_unstable();
        digest.update(format!("{suite}{sorted:?}").as_bytes());

        match add_files(&mut digest, files) {
            Ok(stamps) => Some(Key {
                suite: suite.into(),
                digest: digest.hex(),
                stamps,
            }),
            Err(error) => {
                eprintln!("check cache unavailable: {error}");
                None
            }
        }
    }

    pub fn hit(&mut self, key: &Option<Key>) -> bool {
        let Some(key) = key else {
            return false;
        };

        let matched = self
            .directory
            .join(format!("{}-{}", key.suite, key.digest))
            .is_file();
        self.outcomes.push(format!(
            "cache {} {}",
            key.suite,
            if matched { "hit" } else { "miss" }
        ));

        matched
    }

    pub fn passed(&mut self, key: Option<Key>) {
        self.pending.extend(key);
    }

    pub fn commit(&self) {
        if self.pending.is_empty() {
            return;
        }

        let unchanged = main_inputs().ok().flatten() == self.inputs;
        let refreshed = self.snapshot().map(Sha256::finish);

        if !unchanged || refreshed.is_none() || refreshed != self.base.clone().map(Sha256::finish) {
            return;
        }

        let _ = std::fs::create_dir_all(&self.directory);

        for key in &self.pending {
            let same = key
                .stamps
                .iter()
                .all(|(path, old)| std::fs::metadata(path).is_ok_and(|m| stamp(&m) == *old));

            if same {
                let _ = std::fs::File::create(
                    self.directory.join(format!("{}-{}", key.suite, key.digest)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tracked_inputs;
    use std::path::PathBuf;

    #[test]
    fn gitlinks_contribute_their_pins_instead_of_directories() {
        let listing = b"100644 abcd 0\tCargo.toml\x00160000 efgh 0\tvendor-component\0";
        let inputs = tracked_inputs(listing).unwrap();
        assert_eq!(inputs.paths, [PathBuf::from("Cargo.toml")]);
        assert_eq!(inputs.links, [b"160000 efgh 0\tvendor-component".to_vec()]);
        assert_ne!(
            inputs,
            tracked_inputs(b"100644 abcd 0\tCargo.toml\x00160000 qrst 0\tvendor-component\0")
                .unwrap()
        );
    }
}
