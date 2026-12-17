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
