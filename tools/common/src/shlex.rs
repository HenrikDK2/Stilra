//! POSIX shell quoting for private session commands.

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

/// `shlex.join`: the words quoted and separated by spaces.
pub fn join(words: &[String]) -> String {
    words
        .iter()
        .map(|word| quote(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `shlex.split` for plain command lines: whitespace words with `'...'`, `"..."` and `\` quoting.
pub fn split(line: &str) -> Vec<String> {
    let (mut words, mut word, mut open) = (Vec::new(), String::new(), false);
    let mut chars = line.chars();

    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                open = true;
                word.extend(chars.by_ref().take_while(|&q| q != '\''));
            }
            '"' => {
                open = true;

                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                open = true;
                word.extend(chars.next());
            }
            c if c.is_whitespace() => {
                if open {
                    words.push(std::mem::take(&mut word));
                    open = false;
                }
            }
            c => {
                open = true;
                word.push(c);
            }
        }
    }

    if open {
        words.push(word);
    }

    words
}

/// Like `split`, but `None` on an unterminated quote or trailing escape (Python `shlex.split`); `None` on an unterminated quote or escape.
pub fn split_strict(text: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = text.chars();

    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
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
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => {
                            let next = chars.next()?;
                            if next != '"' && next != '\\' {
                                word.push('\\');
                            }
                            word.push(next);
                        }
                        other => word.push(other),
                    }
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next()?);
            }
            other => {
                started = true;
                word.push(other);
            }
        }
    }

    if started {
        words.push(word);
    }

    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_and_split_round_trip() {
        let words: Vec<String> = ["just", "t", "a b", "it's", ""].map(String::from).to_vec();
        assert_eq!(split(&join(&words)), words);
        assert_eq!(split("a  \"b c\" d\\ e"), ["a", "b c", "d e"]);
    }
}

#[cfg(test)]
mod strict_tests {
    use super::split_strict as split;

    #[test]
    fn splits_like_python() {
        assert_eq!(
            split(r#"a 'b c' "d \" e" f\ g "" h"#).unwrap(),
            ["a", "b c", "d \" e", "f g", "", "h"]
        );
        assert_eq!(split(r#""a\b""#).unwrap(), [r"a\b"]);
        assert!(split("a 'b").is_none());
        assert!(split("a\\").is_none());
        assert!(split("  ").unwrap().is_empty());
    }
}
