//! POSIX shell word splitting and quoting, matching Python's `shlex.split` / `shlex.quote`.

/// Split like `shlex.split(text, comments)`; `None` on an unterminated quote or trailing `\`.
pub fn split(text: &str, comments: bool) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars();

    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '#' if comments => {
                chars.by_ref().find(|x| *x == '\n');

                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\\' => {
                word.push(chars.next()?);
                started = true;
            }
            '\'' => {
                started = true;

                loop {
                    match chars.next()? {
                        '\'' => break,
                        other => word.push(other),
                    }
                }
            }
            '"' => {
                started = true;
                double_quoted(&mut chars, &mut word)?;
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

    Some(words)
}

fn double_quoted(chars: &mut std::str::Chars, word: &mut String) -> Option<()> {
    loop {
        match chars.next()? {
            '"' => return Some(()),
            '\\' => {
                let escaped = chars.next()?;

                if escaped != '"' && escaped != '\\' {
                    word.push('\\');
                }

                word.push(escaped);
            }
            other => word.push(other),
        }
    }
}

/// `shlex.quote`.
pub fn quote(word: &str) -> String {
    if word.is_empty() {
        return "''".to_string();
    }

    let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);

    if word.chars().all(safe) {
        return word.to_string();
    }

    format!("'{}'", word.replace('\'', "'\"'\"'"))
}

/// `shlex.join`.
pub fn join(words: &[String]) -> String {
    words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ")
}
