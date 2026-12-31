//! Interpreter and dispatcher target extraction for `flatpak`, Python, shells,
//! Node/Electron, Ruby/Perl, `appimage-run`, and Wine.

use super::{
    appimage,
    command::{Extracted, is_python, is_shell, is_wine, push_path_aliases, specific},
};

fn is_flatpak_value_flag(arg: &str) -> bool {
    matches!(
        arg,
        "--arch"
            | "--branch"
            | "--commit"
            | "--runtime"
            | "--runtime-version"
            | "--runtime-commit"
            | "--command"
            | "--cwd"
            | "--env"
            | "--filesystem"
            | "--nofilesystem"
            | "--socket"
            | "--nosocket"
            | "--device"
            | "--nodevice"
            | "--share"
            | "--unshare"
            | "--allow"
            | "--disallow"
            | "--own-name"
            | "--talk-name"
            | "--no-talk-name"
            | "--system-own-name"
            | "--system-talk-name"
            | "--system-no-talk-name"
            | "--persist"
            | "--add-policy"
            | "--remove-policy"
            | "--unset-env"
            | "--env-fd"
            | "--parent-pid"
            | "--parent-expose-pids"
            | "--parent-share-pids"
            | "--instance-id-fd"
            | "--sandbox-expose"
            | "--sandbox-expose-ro"
            | "--sandbox-expose-path"
            | "--sandbox-expose-path-ro"
    )
}

fn is_node_value_flag(arg: &str) -> bool {
    matches!(
        arg,
        "-r" | "--require"
            | "--import"
            | "--loader"
            | "--experimental-loader"
            | "--conditions"
            | "-C"
            | "--env-file"
            | "--user-data-dir"
    )
}

pub(super) fn extract_flatpak(args: &[&str], out: &mut Vec<String>) {
    let Some(app_id) = flatpak_app_id(args) else {
        return;
    };

    let lower = app_id.to_ascii_lowercase();

    if specific(&lower) {
        out.push(lower.clone());
    }

    if let Some((_, suffix)) = lower.rsplit_once('.')
        && specific(suffix)
    {
        out.push(suffix.to_owned());
    }
}

fn flatpak_app_id<'a>(args: &'a [&'a str]) -> Option<&'a str> {
    let mut i = 0;

    while i < args.len() {
        let arg = args[i];

        if arg == "run" {
            let raw = first_non_flag(&args[i + 1..], is_flatpak_value_flag)?;
            let app_id = raw.split('/').next()?;
            return (!app_id.is_empty()).then_some(app_id);
        }

        if arg.starts_with('-') {
            i += 1;
        } else {
            return None;
        }
    }

    None
}

pub(super) fn extract_interpreter(prog: &str, args: &[&str], out: &mut Extracted) {
    if is_python(prog) {
        extract_python(args, &mut out.aliases);
    } else if is_shell(prog) {
        if let Some(script) = shell_target(args) {
            push_path_aliases(script, false, &mut out.aliases);
        }
    } else if matches!(prog, "node" | "electron") {
        if let Some(script) = script_target(
            args,
            |arg| matches!(arg, "-e" | "--eval" | "-p" | "--print"),
            is_node_value_flag,
        ) {
            push_path_aliases(script, false, &mut out.aliases);
        }
    } else if matches!(prog, "ruby" | "perl") {
        if let Some(script) = script_target(
            args,
            |arg| matches!(arg, "-e" | "-E"),
            |arg| matches!(arg, "-I" | "-r" | "-C" | "-M"),
        ) {
            push_path_aliases(script, false, &mut out.aliases);
        }
    } else if prog == "appimage-run" {
        if let Some(target) = first_non_flag(args, |_| false) {
            if target.starts_with('/') {
                if appimage::is_appimage_path(target) {
                    out.appimage_path = Some(target.to_owned());
                }

                out.exec_path = Some(target.to_owned());
            }

            push_path_aliases(target, false, &mut out.aliases);
        }
    } else if is_wine(prog)
        && let Some(target) = first_non_flag(args, |_| false)
    {
        push_path_aliases(target, true, &mut out.aliases);
    }
}

fn extract_python(args: &[&str], out: &mut Vec<String>) {
    let mut i = 0;

    while i < args.len() {
        let arg = args[i];

        if arg == "-" {
            return;
        }

        if arg == "--" {
            if let Some(script) = args.get(i + 1) {
                push_path_aliases(script, false, out);
            }

            return;
        }

        if arg == "--check-hash-based-pycs" {
            i += 2;
            continue;
        }

        if arg.starts_with("--") {
            i += 1;
            continue;
        }

        if let Some(flags) = arg.strip_prefix('-') {
            let mut step = 1;

            for (idx, ch) in flags.char_indices() {
                let tail = &flags[idx + ch.len_utf8()..];

                match ch {
                    'c' => return,
                    'm' => {
                        let module = if tail.is_empty() {
                            args.get(i + 1).copied()
                        } else {
                            Some(tail)
                        };

                        if let Some(module) = module {
                            push_python_module(module, out);
                        }

                        return;
                    }
                    'W' | 'X' => {
                        if tail.is_empty() {
                            step = 2;
                        }

                        break;
                    }
                    _ => {}
                }
            }

            i += step;
        } else {
            push_path_aliases(arg, false, out);
            return;
        }
    }
}

fn push_python_module(module: &str, out: &mut Vec<String>) {
    let lower = module.to_ascii_lowercase();
    let usable = |name: &str| specific(name) && !matches!(name, "main" | "__main__");

    if usable(&lower) {
        out.push(lower.clone());
    }

    let Some((prefix, last)) = lower.rsplit_once('.') else {
        return;
    };

    let candidate = if matches!(last, "main" | "__main__") {
        prefix.rsplit('.').next().unwrap_or(prefix)
    } else {
        last
    };

    if usable(candidate) {
        out.push(candidate.to_owned());
    }
}

fn shell_target<'a>(args: &'a [&'a str]) -> Option<&'a str> {
    let mut i = 0;

    while i < args.len() {
        let arg = args[i];

        if arg == "-" || arg == "-c" {
            return None;
        }

        if arg == "--" {
            return args.get(i + 1).copied();
        }

        if matches!(arg, "-o" | "+o") {
            i += 2;
        } else if arg.starts_with('-') || arg.starts_with('+') {
            if arg.starts_with('-') && !arg.starts_with("--") && arg.contains('c') {
                return None;
            }

            i += 1;
        } else {
            return Some(arg);
        }
    }

    None
}

fn script_target<'a>(
    args: &'a [&'a str],
    is_inline_flag: fn(&str) -> bool,
    is_value_flag: fn(&str) -> bool,
) -> Option<&'a str> {
    let mut i = 0;

    while i < args.len() {
        let arg = args[i];

        if arg == "-" || is_inline_flag(arg) {
            return None;
        }

        if arg == "--" {
            return args.get(i + 1).copied();
        }

        if is_value_flag(arg) {
            i += 2;
        } else if arg.starts_with('-') {
            i += 1;
        } else {
            return Some(arg);
        }
    }

    None
}

pub(super) fn first_non_flag<'a>(
    args: &'a [&'a str],
    is_value_flag: fn(&str) -> bool,
) -> Option<&'a str> {
    script_target(args, |_| false, is_value_flag)
}
