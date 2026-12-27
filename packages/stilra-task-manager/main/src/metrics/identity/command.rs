//! Command-line unwrapping and alias extraction shared by desktop catalog scanning
//! and procfs `cmdline` matching.

use super::{appimage, launchers};

/// Information extracted from a desktop `Exec` vector or process `cmdline`.
#[derive(Default)]
pub(super) struct Extracted {
    pub exec_path: Option<String>,
    pub aliases: Vec<String>,
    pub appimage_path: Option<String>,
    pub dispatched: bool,
}

/// A launcher using a common interpreter or dispatcher does not own it.
pub(super) fn specific(name: &str) -> bool {
    !name.is_empty()
        && !is_interpreter(name)
        && !matches!(
            name,
            "env" | "java" | "flatpak" | "snap" | "gio" | "xdg-open" | "wineserver"
        )
}

pub(super) fn is_interpreter(name: &str) -> bool {
    is_python(name)
        || is_wine(name)
        || matches!(
            name,
            "sh" | "bash"
                | "dash"
                | "zsh"
                | "fish"
                | "node"
                | "electron"
                | "ruby"
                | "perl"
                | "appimage-run"
        )
}

pub(super) fn is_python(name: &str) -> bool {
    name.starts_with("python")
}

pub(super) fn is_wine(name: &str) -> bool {
    name == "wine" || name == "wine64" || name.starts_with("wine-") || name.starts_with("wine64-")
}

pub(super) fn unwrap_nix_wrapper(name: &str) -> &str {
    name.strip_prefix('.')
        .and_then(|s| s.strip_suffix("-wrapped"))
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
}

pub(super) fn basename(token: &str, windows_sep: bool) -> Option<&str> {
    let trimmed = if windows_sep {
        token.trim_end_matches(['/', '\\'])
    } else {
        token.trim_end_matches('/')
    };

    let name = if windows_sep {
        trimmed.rsplit(['/', '\\']).next()?
    } else {
        trimmed.rsplit('/').next()?
    };

    (!name.is_empty()).then_some(name)
}

pub(super) fn strip_script_ext(name: &str) -> Option<&str> {
    for ext in [".py", ".sh", ".js", ".appimage", ".exe"] {
        if let Some(stem) = name.strip_suffix(ext) {
            return (!stem.is_empty()).then_some(stem);
        }
    }

    None
}

/// Returns hyphen/underscore normalized variants distinct from `alias`.
pub(super) fn normalized_variants(alias: &str) -> [Option<String>; 2] {
    let hyphen = alias.contains('_').then(|| alias.replace('_', "-"));
    let underscore = alias.contains('-').then(|| alias.replace('-', "_"));
    [hyphen, underscore]
}

/// Skips leading `env` invocations, their options, and `KEY=VALUE` assignments.
pub(super) fn unwrap_env<'a>(mut words: &'a [&'a str]) -> &'a [&'a str] {
    while let Some((first, rest)) = words.split_first() {
        let Some(base) = basename(first, false).map(unwrap_nix_wrapper) else {
            break;
        };

        if !base.eq_ignore_ascii_case("env") {
            break;
        }

        words = skip_env_args(rest);
    }

    words
}

fn skip_env_args<'a>(args: &'a [&'a str]) -> &'a [&'a str] {
    const VALUE_FLAGS: &[&str] = &[
        "-u",
        "-C",
        "-P",
        "-a",
        "--unset",
        "--chdir",
        "--argv0",
        "--block-signal",
        "--default-signal",
        "--ignore-signal",
    ];
    let mut i = 0;
    let mut options = true;

    while i < args.len() {
        let arg = args[i];

        if options {
            if arg == "--" {
                options = false;
                i += 1;
                continue;
            }

            if VALUE_FLAGS.contains(&arg) {
                i += 2;
                continue;
            }

            if arg.starts_with('-') && arg.len() > 1 {
                i += 1;
                continue;
            }
        }

        if is_env_assignment(arg) {
            i += 1;
            continue;
        }

        return &args[i..];
    }

    &[]
}

fn is_env_assignment(token: &str) -> bool {
    let Some((key, _)) = token.split_once('=') else {
        return false;
    };

    !key.is_empty() && !key.contains('/')
}

/// Extracts candidate aliases and paths from a command vector.
pub(super) fn extract_command(words: &[&str]) -> Extracted {
    let mut out = Extracted::default();
    let unwrapped = unwrap_env(words);
    let Some((program, rest)) = unwrapped.split_first() else {
        return out;
    };

    let Some(base) = basename(program, false) else {
        return out;
    };

    let prog = unwrap_nix_wrapper(base).to_ascii_lowercase();

    if prog == "flatpak" {
        out.dispatched = true;
        launchers::extract_flatpak(rest, &mut out.aliases);
        return out;
    }

    if is_interpreter(&prog) {
        out.dispatched = true;
        launchers::extract_interpreter(&prog, rest, &mut out);
        return out;
    }

    if specific(&prog) {
        if program.starts_with('/') {
            out.exec_path = Some((*program).to_owned());
        }

        if appimage::is_appimage_path(program) {
            out.appimage_path = Some((*program).to_owned());
        }

        push_target_aliases(&prog, &mut out.aliases);
    }

    out
}

pub(super) fn extract_first_target(args: &[&str], out: &mut Vec<String>) {
    if let Some(target) = launchers::first_non_flag(args, &[]) {
        push_path_aliases(target, false, out);
    }
}

pub(super) fn push_path_aliases(target: &str, windows_sep: bool, out: &mut Vec<String>) {
    let Some(base) = basename(target, windows_sep) else {
        return;
    };

    let lower = unwrap_nix_wrapper(base).to_ascii_lowercase();
    push_target_aliases(&lower, out);
}

fn push_target_aliases(lower: &str, out: &mut Vec<String>) {
    if specific(lower) {
        out.push(lower.to_owned());
    }

    if let Some(stem) = strip_script_ext(lower)
        && specific(stem)
    {
        out.push(stem.to_owned());
    }
}
