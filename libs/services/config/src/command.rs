/// Splits a command line into words. Double quotes group words; `\"` and `\\`
/// escape a quote or backslash.
///
/// ```text
/// let words = stilra_config::command_words(r#"foot --title "Work files""#)?;
/// assert_eq!(words, ["foot", "--title", "Work files"]);
/// ```
pub fn command_words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = line.chars().peekable();

    while let Some(character) = chars.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some('"' | '\\')) => {
                word.push(chars.next().expect("peeked"))
            }
            whitespace if whitespace.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }

                continue;
            }
            other => word.push(other),
        }

        // A quote alone also starts a word, so `""` yields an empty word.
        started = true;
    }

    if quoted {
        return Err("Close the double quote.");
    }

    if started {
        words.push(word);
    }

    if words.first().is_none_or(String::is_empty) {
        return Err("Enter a command name.");
    }

    Ok(words)
}
