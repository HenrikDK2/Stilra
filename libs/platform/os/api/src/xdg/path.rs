use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Expands a leading tilde and dollar variables with caller-supplied lookups.
/// Unknown or malformed tokens stay literal. Replacement values are used once.
///
/// ```text
/// use stilra_os_api::xdg::expand_path;
/// let path = expand_path("${HOME}/My Files", |name| {
///     (name == "HOME").then(|| "/home/alex".into())
/// }, |_| None);
/// assert_eq!(path.to_str(), Some("/home/alex/My Files"));
/// ```
pub fn expand_path(
    mut input: &str,
    mut variable: impl FnMut(&str) -> Option<OsString>,
    user_home: impl FnOnce(&str) -> Option<PathBuf>,
) -> PathBuf {
    let mut expanded = OsString::with_capacity(input.len());

    if let Some(tail) = input.strip_prefix('~') {
        let name = tail.split('/').next().unwrap_or_default();

        let home = if name.is_empty() {
            variable("HOME").map(PathBuf::from)
        } else {
            user_home(name)
        };
        let prefix = 1 + name.len();

        match home {
            Some(home) => expanded.push(home.as_os_str()),
            None => expanded.push(&input[..prefix]),
        }

        input = &input[prefix..];
    }

    while let Some(dollar) = input.find('$') {
        expanded.push(&input[..dollar]);
        input = &input[dollar..];
        let (length, name) = variable_token(input);

        match name.and_then(&mut variable) {
            Some(value) => expanded.push(value),
            None => expanded.push(&input[..length]),
        }

        input = &input[length..];
    }

    expanded.push(input);
    PathBuf::from(expanded)
}

fn variable_token(input: &str) -> (usize, Option<&str>) {
    if let Some(body) = input.strip_prefix("${") {
        let mut depth = 1;

        for (index, byte) in body.bytes().enumerate() {
            match byte {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }

            if depth == 0 {
                let name = &body[..index];
                let valid = !name.is_empty() && name_len(name) == name.len();

                return (index + 3, valid.then_some(name));
            }
        }

        return (input.len(), None);
    }

    if input.starts_with("$$") {
        return (2, None);
    }

    let length = 1 + name_len(&input[1..]);

    (length, (length > 1).then_some(&input[1..length]))
}

fn name_len(input: &str) -> usize {
    input
        .bytes()
        .enumerate()
        .take_while(|&(index, byte)| {
            byte == b'_' || byte.is_ascii_alphabetic() || (index > 0 && byte.is_ascii_digit())
        })
        .count()
}

/// Resolves a path field using the process environment, XDG defaults and system accounts.
/// Relative results use `current`. Run on a worker because account and XDG lookup can block.
///
/// ```no_run
/// use std::path::Path;
/// let path = stilra_os_api::xdg::resolve_path("$HOME/My Files", Path::new("/"));
/// ```
pub fn resolve_path(input: &str, current: &Path) -> PathBuf {
    current.join(expand_path(
        input,
        |name| path_variable(name, current),
        account_home,
    ))
}

fn path_variable(name: &str, current: &Path) -> Option<OsString> {
    let path = match name {
        "HOME" => super::home(),
        "USER" => return super::non_empty(name),
        "XDG_CONFIG_HOME" => super::config_home(),
        "XDG_DATA_HOME" => super::data_home(),
        "XDG_CACHE_HOME" => super::cache_home(),
        "XDG_STATE_HOME" => super::state_home(),
        "XDG_RUNTIME_DIR" => super::runtime_dir(),
        "TMPDIR" => Some(env::temp_dir()),
        "PWD" => return super::non_empty(name).or_else(|| Some(current.as_os_str().to_owned())),
        "XDG_DESKTOP_DIR" => super::named_user_dir(name, "Desktop"),
        "XDG_DOWNLOAD_DIR" => super::named_user_dir(name, "Downloads"),
        "XDG_DOCUMENTS_DIR" => super::named_user_dir(name, "Documents"),
        "XDG_MUSIC_DIR" => super::named_user_dir(name, "Music"),
        "XDG_PICTURES_DIR" => super::pictures_dir(),
        "XDG_VIDEOS_DIR" => super::named_user_dir(name, "Videos"),
        "XDG_TEMPLATES_DIR" => super::named_user_dir(name, "Templates"),
        "XDG_PUBLICSHARE_DIR" => super::named_user_dir(name, "Public"),
        _ => None,
    };

    path.map(PathBuf::into_os_string)
}

fn account_home(name: &str) -> Option<PathBuf> {
    let passwd = match Command::new("getent").args(["--", "passwd", name]).output() {
        Ok(output) if output.status.success() => output.stdout,
        Ok(_) => return None,
        Err(_) => fs::read("/etc/passwd").ok()?,
    };

    passwd.split(|&byte| byte == b'\n').find_map(|line| {
        use std::os::unix::ffi::OsStrExt;

        let mut fields = line.split(|&byte| byte == b':');
        let user = fields.next()?;
        let home = fields.nth(4)?;

        (user == name.as_bytes() && home.starts_with(b"/"))
            .then(|| PathBuf::from(std::ffi::OsStr::from_bytes(home)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_valid_tokens_and_preserves_every_other_byte() {
        let variable = |name: &str| match name {
            "HOME" => Some("/home/alex".into()),
            "USER" => Some("alex".into()),
            "TMPDIR" => Some("$HOME".into()),
            _ => None,
        };

        let account = |name: &str| (name == "sam").then(|| PathBuf::from("/home/sam"));

        for (input, expected) in [
            ("", ""),
            ("${}", "${}"),
            ("${", "${"),
            ("${broken/$HOME", "${broken/$HOME"),
            ("$$", "$$"),
            ("$$HOME", "$$HOME"),
            ("tail$", "tail$"),
            ("${${HOME}}/$USER", "${${HOME}}/alex"),
            ("$UNKNOWN/${UNDEFINED}", "$UNKNOWN/${UNDEFINED}"),
            ("$TMPDIR", "$HOME"),
            ("~", "/home/alex"),
            ("~sam", "/home/sam"),
            ("~sam/Shared Files/", "/home/sam/Shared Files/"),
            ("~unknown/$USER", "~unknown/alex"),
            ("./~/literal", "./~/literal"),
            ("${HOME}/My Files/$USER", "/home/alex/My Files/alex"),
            ("$HOME/फ़ाइल", "/home/alex/फ़ाइल"),
        ] {
            assert_eq!(
                expand_path(input, variable, account).as_os_str(),
                expected,
                "{input:?}"
            );
        }
    }
}
