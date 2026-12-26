//! `Exec` line expansion: quoting and field codes.

use super::DesktopEntry;
use std::{ffi::OsString, path::Path};
use stilra_file_uri as file_uri;

/// Everything an `Exec` field code can stand for.
struct Context<'a> {
    entry: &'a DesktopEntry,
    paths: Vec<OsString>,
    urls: Vec<OsString>,
}

impl DesktopEntry {
    /// Executable basename for identity matching, using the same field-code
    /// expansion as a launch without documents. Never searches PATH or runs it.
    pub fn command_basename(&self) -> Option<String> {
        Some(
            Path::new(self.command(&[])?.first()?)
                .file_name()?
                .to_str()?
                .to_owned(),
        )
    }

    /// Validate Exec and TryExec for direct activation and expand with no documents.
    pub fn launcher_command(&self) -> Option<Vec<OsString>> {
        if self.hidden || !self.available_for_file() {
            return None;
        }
        self.native_command(&[])
    }

    /// The selected file must never expand into the program position.
    pub(crate) fn available_for_file(&self) -> bool {
        let Some(exec) = self.exec.as_deref().filter(|line| !line.contains('\0')) else {
            return false;
        };
        let (words, balanced) = parse_words(exec);
        let Some(program) = words.first() else {
            return false;
        };

        balanced
            && !program.contains('%')
            && valid_codes(exec)
            && program_available(program)
            && self.try_exec.as_deref().is_none_or(program_available)
    }

    /// Infer only a direct document argument, never a command or interpolated string.
    pub(crate) fn accepts_document(&self) -> bool {
        if self.terminal || !self.available_for_file() {
            return false;
        }
        let words = split_words(self.exec.as_deref().unwrap_or_default());
        let Some((program, args)) = words.split_first() else {
            return false;
        };
        let name = Path::new(program)
            .file_name()
            .and_then(|name| name.to_str());
        if matches!(
            name,
            Some(
                "sh" | "bash"
                    | "dash"
                    | "zsh"
                    | "fish"
                    | "ksh"
                    | "env"
                    | "python"
                    | "python3"
                    | "perl"
                    | "ruby"
                    | "node"
                    | "exec"
            )
        ) {
            return false;
        }

        let mut files = 0;
        for arg in args {
            match arg.as_str() {
                "%f" | "%F" | "%u" | "%U" => files += 1,
                "-c" | "-e" | "--command" | "--execute" | "--eval" => return false,
                _ if arg.contains('%') => return false,
                _ => {}
            }
        }

        files == 1
    }

    /// Whether `Exec` has a file or URL field code (`%f %F %u %U`), so opening files makes sense.
    pub fn takes_files(&self) -> bool {
        self.exec
            .as_deref()
            .is_some_and(|exec| split_words(exec).iter().any(|word| has_file_code(word)))
    }

    /// The argument vector that runs the entry, `targets` (paths or URLs) filling its file codes.
    ///
    /// `%f %F` take paths (`file://` URLs are decoded, other URLs dropped). `%u %U` take URLs
    /// (paths become `file://` URLs). The single-target codes use the first target only.
    /// `%i`, `%c` and `%k` expand to the icon, name and file path. Deprecated codes vanish.
    /// Returns `None` without an `Exec` or when an argument cannot be represented as text.
    pub fn command(&self, targets: &[&str]) -> Option<Vec<String>> {
        self.native_command(targets)?
            .into_iter()
            .map(|arg| arg.into_string().ok())
            .collect()
    }

    pub(crate) fn native_command(&self, targets: &[&str]) -> Option<Vec<OsString>> {
        let context = Context {
            entry: self,
            paths: targets
                .iter()
                .filter_map(|target| to_path(target))
                .collect(),
            urls: targets.iter().map(|target| to_url(target).into()).collect(),
        };

        self.expand(&context)
    }

    /// Builds an argv for one selected file. Entries without file codes receive the path last.
    pub fn file_command(&self, path: &Path) -> Option<Vec<OsString>> {
        let context = Context {
            entry: self,
            paths: vec![path.into()],
            urls: vec![file_uri::encode(path).into()],
        };

        let mut argv = self.expand(&context)?;

        if !self.takes_files() {
            argv.push(path.into());
        }

        Some(argv)
    }

    fn expand(&self, context: &Context) -> Option<Vec<OsString>> {
        let argv: Vec<_> = split_words(self.exec.as_deref()?)
            .iter()
            .flat_map(|word| expand_word(word, context))
            .collect();

        Some(argv).filter(|argv| !argv.is_empty())
    }
}

fn program_available(program: &str) -> bool {
    if program.contains('/') {
        let path = Path::new(program);
        path.is_absolute() && crate::is_executable(path)
    } else {
        !program.is_empty() && crate::executable(program).is_some()
    }
}

fn valid_codes(exec: &str) -> bool {
    let mut chars = exec.chars();

    while let Some(ch) = chars.next() {
        if ch == '%'
            && !chars
                .next()
                .is_some_and(|code| "%fFuUickdDnNvm".contains(code))
        {
            return false;
        }
    }

    true
}

/// Tokenizes a desktop `Exec` value, requiring balanced quotes and at least one word.
///
/// Double quotes group words; backslashes escape a character only inside quotes.
/// Empty words, NUL and field codes are retained for the caller to validate or expand.
///
/// ```
/// let words = stilra_desktop_entries::exec_words(r#"tool "a b""#).unwrap();
/// assert_eq!(words, ["tool", "a b"]);
/// ```
pub fn exec_words(exec: &str) -> Option<Vec<String>> {
    let (words, balanced) = parse_words(exec);
    (balanced && !words.is_empty()).then_some(words)
}

/// Splits on unquoted whitespace; inside double quotes a backslash escapes the next character.
fn split_words(exec: &str) -> Vec<String> {
    parse_words(exec).0
}

fn parse_words(exec: &str) -> (Vec<String>, bool) {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars();

    while let Some(character) = chars.next() {
        match character {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                word.extend(chars.next());
                started = true;
            }
            space if space.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            other => {
                word.push(other);
                started = true;
            }
        }
    }

    if started {
        words.push(word);
    }

    (words, !quoted)
}

fn has_file_code(word: &str) -> bool {
    // Consume both characters of %% so %%F stays literal during file detection.
    let mut chars = word.chars();
    while let Some(ch) = chars.next() {
        if ch == '%' && matches!(chars.next(), Some('f' | 'F' | 'u' | 'U')) {
            return true;
        }
    }
    false
}

/// A word that is exactly a list code becomes one argument per target; others substitute in place.
fn expand_word(word: &str, context: &Context) -> Vec<OsString> {
    match word {
        // An explicitly quoted empty argument survives even when absent field codes vanish.
        "" => return vec![OsString::new()],
        "%F" => return context.paths.clone(),
        "%U" => return context.urls.clone(),
        "%i" => return icon_arguments(context.entry),
        _ => {}
    }

    let mut text = OsString::new();
    let mut buffer = [0; 4];
    let mut chars = word.chars();
    let mut missing_target = false;

    while let Some(character) = chars.next() {
        if character != '%' {
            text.push(character.encode_utf8(&mut buffer));

            continue;
        }

        match chars.next() {
            Some('%') => text.push("%"),
            Some('f' | 'F') => missing_target |= push_first(&mut text, &context.paths),
            Some('u' | 'U') => missing_target |= push_first(&mut text, &context.urls),
            Some('c') => text.push(&context.entry.name),
            Some('k') => text.push(&context.entry.path),
            Some('i') => text.push(context.entry.icon.as_deref().unwrap_or_default()),
            _ => {}
        }
    }

    if missing_target || text.is_empty() {
        return Vec::new();
    }

    vec![text]
}

fn icon_arguments(entry: &DesktopEntry) -> Vec<OsString> {
    match &entry.icon {
        Some(icon) => vec!["--icon".into(), icon.into()],
        None => Vec::new(),
    }
}

/// Appends the first of `targets`; true when there is none.
fn push_first(text: &mut OsString, targets: &[OsString]) -> bool {
    match targets.first() {
        Some(target) => {
            text.push(target);

            false
        }
        None => true,
    }
}

fn scheme(target: &str) -> Option<(&str, &str)> {
    let (name, rest) = target.split_once(':')?;
    let mut bytes = name.bytes();
    (bytes.next()?.is_ascii_alphabetic()
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))
    .then_some((name, rest))
}

fn to_path(target: &str) -> Option<OsString> {
    let Some((name, rest)) = scheme(target) else {
        return Some(target.into());
    };
    if !name.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = if rest.starts_with("//") {
        file_uri::decode(&format!("file:{rest}"))?
    } else {
        file_uri::decode_path(rest)?
    };
    path.is_absolute().then(|| path.into_os_string())
}

fn to_url(target: &str) -> String {
    if scheme(target).is_some() {
        return target.to_owned();
    }

    file_uri::encode(Path::new(target))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    #[test]
    fn file_codes_keep_native_bytes_and_local_authority() {
        let entry = DesktopEntry {
            exec: Some("editor %f %u".into()),
            ..DesktopEntry::default()
        };

        let path = Path::new(OsStr::from_bytes(b"/notes/one %\xff.txt"));
        let uri = "file:///notes/one%20%25%FF.txt";
        assert_eq!(file_uri::decode(uri).as_deref(), Some(path));
        let args = entry.file_command(path).unwrap();
        assert_eq!(args[1], path);
        assert_eq!(args[2], uri);
        assert_eq!(entry.native_command(&[uri]).unwrap(), args);
        assert_eq!(to_path("file://localhost/notes"), Some("/notes".into()));

        for invalid in ["file://other/notes", "file:///notes%00", "file:///notes%"] {
            assert_eq!(to_path(invalid), None);
        }
    }
}
