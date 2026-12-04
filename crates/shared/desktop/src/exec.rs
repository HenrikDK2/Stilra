//! `Exec` line expansion: quoting and field codes.

use super::DesktopEntry;

/// Everything an `Exec` field code can stand for.
struct Context<'a> {
    entry: &'a DesktopEntry,
    paths: Vec<String>,
    urls: Vec<String>,
}

impl DesktopEntry {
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
    /// `None` without an `Exec`.
    pub fn command(&self, targets: &[&str]) -> Option<Vec<String>> {
        let exec = self.exec.as_deref()?;
        let context = Context {
            entry: self,
            paths: targets
                .iter()
                .filter_map(|target| to_path(target))
                .collect(),
            urls: targets.iter().map(|target| to_url(target)).collect(),
        };

        let argv: Vec<String> = split_words(exec)
            .iter()
            .flat_map(|word| expand_word(word, &context))
            .collect();

        Some(argv).filter(|argv| !argv.is_empty())
    }
}

/// Splits on unquoted whitespace; inside double quotes a backslash escapes the next character.
fn split_words(exec: &str) -> Vec<String> {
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

    words
}

fn has_file_code(word: &str) -> bool {
    word.contains("%f") || word.contains("%F") || word.contains("%u") || word.contains("%U")
}

/// A word that is exactly a list code becomes one argument per target; others substitute in place.
fn expand_word(word: &str, context: &Context) -> Vec<String> {
    match word {
        "%F" => return context.paths.clone(),
        "%U" => return context.urls.clone(),
        "%i" => return icon_arguments(context.entry),
        _ => {}
    }

    let mut text = String::new();
    let mut chars = word.chars();
    let mut missing_target = false;

    while let Some(character) = chars.next() {
        if character != '%' {
            text.push(character);

            continue;
        }

        match chars.next() {
            Some('%') => text.push('%'),
            Some('f' | 'F') => missing_target |= push_first(&mut text, &context.paths),
            Some('u' | 'U') => missing_target |= push_first(&mut text, &context.urls),
            Some('c') => text.push_str(&context.entry.name),
            Some('k') => text.push_str(&context.entry.path.to_string_lossy()),
            Some('i') => text.push_str(context.entry.icon.as_deref().unwrap_or_default()),
            _ => {}
        }
    }

    if missing_target || text.is_empty() {
        return Vec::new();
    }

    vec![text]
}

fn icon_arguments(entry: &DesktopEntry) -> Vec<String> {
    match &entry.icon {
        Some(icon) => vec!["--icon".to_owned(), icon.clone()],
        None => Vec::new(),
    }
}

/// Appends the first of `targets`; true when there is none.
fn push_first(text: &mut String, targets: &[String]) -> bool {
    match targets.first() {
        Some(target) => {
            text.push_str(target);

            false
        }
        None => true,
    }
}

fn to_path(target: &str) -> Option<String> {
    match target.strip_prefix("file://") {
        Some(rest) => Some(percent_decode(rest.trim_start_matches("localhost"))),
        None if target.contains("://") => None,
        None => Some(target.to_owned()),
    }
}

fn to_url(target: &str) -> String {
    if target.contains("://") {
        return target.to_owned();
    }

    let mut url = String::from("file://");

    for byte in target.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            url.push_str(&format!("%{byte:02X}"));
        }
    }

    url
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;

    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());

        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }

    String::from_utf8_lossy(&decoded).into_owned()
}
