//! `stilra-launch cloud-nix-prep`: prepare Nix in a cloud container whose proxy blocks GitHub archives.
//!
//! Cloud containers reach GitHub through a proxy that serves plain git but refuses
//! `/archive/*.tar.gz` downloads, and their TLS chain ends at a proxy CA that sandboxed fetchers
//! do not trust. This command
//!
//! 1. trusts the proxy CA inside Nix builds (sandbox path plus impure env, written to the
//!    per-user nix.conf),
//! 2. fills every GitHub flake input and every `fetchFromGitHub` source the dev shell needs into
//!    the store from a shallow git clone, so Nix finds the fixed-output paths and never downloads
//!    the archive.
//!
//! Run once per container before the first `nix develop`. Idempotent; a no-op on hosts without
//! the proxy CA.
//!
//! ```text
//! cloud-nix-prep [installable]     # default: the dev shell
//! cloud-nix-prep --configure-only  # only write nix.conf (boot, CA not there yet)
//! cloud-nix-prep --print-key       # print the input key of the default installable
//! ```
//!
//! `tools/scripts/dev/dev` runs this automatically when Nix fails to download. Tests redirect the
//! repository, CA and failure injection through `STILRA_NIX_PREP_{ROOT,CA,FAULT}` and
//! `XDG_CONFIG_HOME`.

use crate::common::{self, Result};
use crate::nix_prep_record::{read_completion, write_completion};
use crate::nix_prep_state::{Fault, input_key, preparation_lock};
use crate::nix_prep_store::{flake_inputs, github_sources, store_valid};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

const MARK: &str = "# stilra cloud-nix-prep v2";

struct Config {
    root: PathBuf,
    ca: PathBuf,
    conf: PathBuf,
    stamp: PathBuf,
    fault: Fault,
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

impl Config {
    fn from_env() -> Result<Self> {
        let root = variable("STILRA_NIX_PREP_ROOT")
            .map_or_else(|| common::repo::root().to_path_buf(), PathBuf::from);
        let config_home = match variable("XDG_CONFIG_HOME") {
            Some(home) => PathBuf::from(home),
            None => PathBuf::from(variable("HOME").ok_or("HOME is not set")?).join(".config"),
        };

        Ok(Self {
            stamp: root.join(".target/dev-env/cloud-nix-prep.stamp"),
            ca: variable("STILRA_NIX_PREP_CA")
                .map_or_else(|| PathBuf::from("/root/.ccr/ca-bundle.crt"), PathBuf::from),
            conf: config_home.join("nix/nix.conf"),
            fault: Fault::parse(&variable("STILRA_NIX_PREP_FAULT").unwrap_or_default()),
            root,
        })
    }

    fn default_installable(&self) -> String {
        format!("{}#devShells.x86_64-linux.default", self.root.display())
    }

    fn stamp_key(&self, installable: &str) -> Result<String> {
        input_key(&self.root, installable, self.fault)
    }
}

fn configure_nix(config: &Config) -> Result<()> {
    let failed = |error: std::io::Error| format!("{}: {error}", config.conf.display());
    let directory = config.conf.parent().unwrap_or(Path::new("."));
    let _lock = preparation_lock(directory)?;
    let mut existing = match fs::read_to_string(&config.conf) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(error) => return Err(failed(error)),
    };

    let ca = config.ca.display();
    let block = format!(
        "{MARK}\nssl-cert-file = {ca}\nextra-sandbox-paths = {ca}\n\
         extra-experimental-features = configurable-impure-env\n\
         impure-env = NIX_GIT_SSL_CAINFO={ca} NIX_SSL_CERT_FILE={ca}\n\
         extra-substituters = https://stilra.cachix.org\n\
         extra-trusted-public-keys = stilra.cachix.org-1:vzsmLN8TjDUunNDfr+DO9liHNcRfMyKD8u4HLycPAlM=\n"
    );

    if existing.match_indices(MARK).any(|(start, _)| {
        (start == 0 || existing.as_bytes()[start - 1] == b'\n')
            && existing[start..].starts_with(&block)
    }) {
        return Ok(());
    }

    // Repair an interrupted append from the old writer. Unrelated settings stay intact.
    if let Some((start, _)) = existing.rmatch_indices(MARK).next()
        && (start == 0 || existing.as_bytes()[start - 1] == b'\n')
        && block.starts_with(&existing[start..])
    {
        existing.truncate(start);
    } else if !existing.is_empty() {
        existing.push_str("\n\n");
    }

    existing.push_str(&block);
    common::persist::write(&config.conf, existing.as_bytes()).map_err(failed)?;
    println!("configured {}", config.conf.display());

    Ok(())
}

fn prepare(config: &Config, installable: &str) -> Result<bool> {
    let _lock = preparation_lock(config.stamp.parent().unwrap_or(&config.root))?;
    configure_nix(config)?;
    let key = config.stamp_key(installable)?;

    if let Some(previous) = read_completion(&config.stamp, &key)
        && store_valid(&previous)?
    {
        return Ok(false);
    }

    let mut paths = flake_inputs(&config.root)?;
    paths.extend(github_sources(installable)?);
    let all: Vec<String> = paths.iter().cloned().collect();

    if !store_valid(&all)? {
        return Err("Nix preparation left missing store paths".into());
    }

    if config.stamp_key(installable)? != key {
        return Err("Nix inputs changed during preparation; retry".into());
    }

    write_completion(&config.stamp, &key, &paths, config.fault)?;

    Ok(true)
}

fn execute(args: &[String]) -> Result<()> {
    let config = Config::from_env()?;

    match args {
        [flag] if flag == "--configure-only" => {
            // Boot-time setup: the proxy CA file appears only after the setup script, so write
            // the config for the later session without checking for it (Nix is not called).
            return configure_nix(&config);
        }
        [flag] if flag == "--print-key" => {
            println!("{}", config.stamp_key(&config.default_installable())?);
            return Ok(());
        }
        _ => {}
    }

    if !config.ca.exists() {
        println!("no proxy CA; nothing to do");
        return Ok(());
    }

    let start = Instant::now();
    let installable = args
        .first()
        .cloned()
        .unwrap_or_else(|| config.default_installable());

    if prepare(&config, &installable)? {
        println!(
            "cloud-nix-prep done in {:.1}s",
            start.elapsed().as_secs_f64()
        );
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    common::finish(execute(args))
}
