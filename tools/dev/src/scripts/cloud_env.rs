//! `cloud-env --exports`: shell text for native cloud build environments. Evaluate it in the
//! calling shell (`eval "$(tools/scripts/dev/cloud-env)"`); an invalid setting prints an error and
//! exits the evaluating shell, as the sourced script did.

use super::env_util::{export, fail, find_in, is_executable, is_set, prepend, var};
use crate::common::sha256::sha256;
use crate::common::{repo, shlex};
use std::fmt::Write as _;
use std::path::Path;
use std::process::{Command, ExitCode};

pub const JUST_VERSION: &str = "1.59.0";
const KEY_INPUTS: [&str; 4] = [
    "nix/rust-toolchain.toml",
    "Cargo.lock",
    ".cargo/config.toml",
    "tools/scripts/dev/mold-linker",
];
const PRIVATE_TARGETS: [&str; 4] = [
    "CARGO_BUILD_BUILD_DIR",
    "CARGO_TARGET_DIR",
    "CARGO_BUILD_TARGET_DIR",
    "WM_COLD_TARGET",
];

/// One shell variable of the environment: `exported` ones reach child processes.
pub struct Setting {
    pub name: &'static str,
    pub value: String,
    pub exported: bool,
}

pub fn tools_dir() -> String {
    var("STILRA_CLOUD_TOOLS").unwrap_or_else(|| "/workspace/.stilra-tools".into())
}

/// The `channel` of the pinned toolchain.
pub fn toolchain(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("nix/rust-toolchain.toml")).ok()?;

    text.lines().find_map(|line| {
        let value = line.strip_prefix("channel = \"")?;
        value.strip_suffix('"').map(str::to_string)
    })
}

/// Cache identity of a worktree: architecture and the contents of its build inputs.
fn build_key(root: &Path) -> String {
    let mut text = format!("{}\n", std::env::consts::ARCH);

    for input in KEY_INPUTS {
        let path = root.join(input);

        if let Ok(bytes) = std::fs::read(&path) {
            let _ = writeln!(text, "{}  {}", sha256(&bytes), path.display());
        }
    }

    sha256(text.as_bytes())[..20].to_string()
}

fn native_packages(root: &Path) -> Option<String> {
    let output = Command::new(root.join("tools/scripts/dev/cloud-packages"))
        .args(["native", "--check"])
        .output()
        .ok()?;

    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout)
            .trim_end()
            .to_string()
    })
}

fn native_settings(native: &str, out: &mut Vec<Setting>) {
    let library = format!("{native}/usr/lib/x86_64-linux-gnu");
    let library = var("LD_LIBRARY_PATH").map_or(library.clone(), |old| format!("{library}:{old}"));
    out.push(Setting {
        name: "LD_LIBRARY_PATH",
        value: library,
        exported: true,
    });
    let icd = format!("{native}/usr/share/vulkan/icd.d/lvp_icd.json");
    let drivers = var("VK_ADD_DRIVER_FILES").unwrap_or_default();

    if !format!(":{drivers}:").contains(&format!(":{icd}:")) {
        let value = if drivers.is_empty() {
            icd
        } else {
            format!("{drivers}:{icd}")
        };
        out.push(Setting {
            name: "VK_ADD_DRIVER_FILES",
            value,
            exported: true,
        });
    }

    out.push(Setting {
        name: "native",
        value: native.into(),
        exported: false,
    });
}

/// The settings, or the error message for an invalid configuration.
pub fn settings() -> Result<Vec<Setting>, String> {
    let root = repo::root();
    let cache = var("STILRA_CLOUD_CACHE");

    if cache
        .as_deref()
        .is_some_and(|cache| !cache.starts_with('/'))
    {
        return Err("STILRA_CLOUD_CACHE must be absolute".into());
    }

    let tools = tools_dir();
    let mut path = std::env::var("PATH").unwrap_or_default();
    let mut out = Vec::new();
    let mut push = |name: &'static str, value: String, exported: bool| {
        out.push(Setting {
            name,
            value,
            exported,
        });
    };

    if is_executable(&Path::new(&tools).join("cargo/bin/rustup")) {
        push(
            "CARGO_HOME",
            var("CARGO_HOME").unwrap_or(format!("{tools}/cargo")),
            true,
        );
        push(
            "RUSTUP_HOME",
            var("RUSTUP_HOME").unwrap_or(format!("{tools}/rustup")),
            true,
        );
        path = prepend(&path, &format!("{tools}/cargo/bin"));
    }

    let channel = toolchain(root).ok_or("cloud-env: nix/rust-toolchain.toml has no channel")?;
    push("RUSTUP_TOOLCHAIN", channel, true);
    let base = cache
        .clone()
        .unwrap_or_else(|| format!("{}/.target/cloud", root.display()));
    let just_root = format!("{base}/just-{JUST_VERSION}");
    push("just_version", JUST_VERSION.into(), false);
    push("just_root", just_root.clone(), false);
    path = format!(
        "{just_root}/bin:{path}:{}/tools/scripts/dev",
        root.display()
    );
    let native = native_packages(root);

    if let Some(native) = &native {
        path = prepend(&path, &format!("{native}/usr/bin"));
    }

    // Keep final executables local. Cargo fingerprints handle features and flags. The canonical
    // worktree identity stays in the key: Cargo can reuse path-embedded artifacts across checkouts.
    let private = PRIVATE_TARGETS.iter().any(|name| is_set(name));
    let build = cache
        .filter(|_| !private)
        .map(|cache| format!("{cache}/build-{}", build_key(root)));
    // Link with mold when the native package set provides it; CI and release builds keep cc otherwise.
    let mold = find_in(&path, "mold").is_some();
    push("PATH", path, true);

    if let Some(native) = native {
        native_settings(&native, &mut out);
    }

    if let Some(build) = build {
        out.push(Setting {
            name: "CARGO_BUILD_BUILD_DIR",
            value: build,
            exported: true,
        });
    }

    if mold {
        let name = "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER";
        out.push(Setting {
            name,
            value: "mold-linker".into(),
            exported: true,
        });
    }

    Ok(out)
}

pub fn exports() -> Vec<String> {
    match settings() {
        Ok(all) => all
            .iter()
            .map(|s| {
                if s.exported {
                    export(s.name, &s.value)
                } else {
                    format!("{}={}", s.name, shlex::quote(&s.value))
                }
            })
            .collect(),
        Err(message) => vec![fail(&message)],
    }
}

pub fn run(args: &[String]) -> ExitCode {
    if args.iter().any(|arg| arg != "--exports") {
        eprintln!("usage: stilra-dev cloud-env [--exports]");
        return ExitCode::from(2);
    }

    println!("{}", exports().join("\n"));
    ExitCode::SUCCESS
}
