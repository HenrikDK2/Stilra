//! Line-level scanning shared by every configuration reader.

/// Returns `line` without its trailing `#` comment; `#` inside double quotes is kept.
///
/// ```
/// use shared_config::uncomment;
///
/// assert_eq!(uncomment("gap = 4 # tight"), "gap = 4 ");
/// assert_eq!(uncomment("title = \"a # b\""), "title = \"a # b\"");
/// ```
pub fn uncomment(line: &str) -> &str {
    let mut quoted = false;
    let mut chars = line.char_indices().peekable();

    while let Some((index, character)) = chars.next() {
        match character {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some((_, '"' | '\\'))) => {
                chars.next();
            }
            '#' if !quoted => return &line[..index],
            _ => {}
        }
    }

    line
}

/// Like [`uncomment`] for a `key = value` line whose value is a color: a `#` that
/// starts the value belongs to the value, so only a later `#` begins a comment.
///
/// ```
/// use shared_config::uncomment_color_value;
///
/// assert_eq!(uncomment_color_value("accent = #3584e4 # blue"), "accent = #3584e4 ");
/// assert_eq!(uncomment_color_value("# accent = #3584e4"), "");
/// ```
pub fn uncomment_color_value(line: &str) -> &str {
    let Some((key, raw)) = line.split_once('=') else {
        return uncomment(line);
    };

    if key.contains('#') {
        return uncomment(line);
    }

    let value = raw.trim_start();
    let start = line.len() - value.len() + usize::from(value.starts_with('#'));

    &line[..start + uncomment(&line[start..]).len()]
}

/// Returns the leading word of a line, ending at whitespace, `=` or `{`.
///
/// ```
/// use shared_config::first_word;
///
/// assert_eq!(first_word("gap=4"), "gap");
/// assert_eq!(first_word("layout main {"), "layout");
/// ```
pub fn first_word(text: &str) -> &str {
    text.split(|character: char| character.is_whitespace() || character == '=' || character == '{')
        .next()
        .unwrap()
}

/// Returns the header text before `{` when the (comment-free, trimmed) line opens a block.
/// A line ending in `}` opens and closes the block.
///
/// ```
/// use shared_config::block_header;
///
/// assert_eq!(block_header("layout main {"), Some("layout main "));
/// assert_eq!(block_header("gaps { inner = 4 }"), None);
/// assert_eq!(block_header("window { }"), Some("window "));
/// assert_eq!(block_header("key = {"), None);
/// ```
pub fn block_header(text: &str) -> Option<&str> {
    if text.contains('=') {
        return None;
    }

    text.strip_suffix('}')
        .unwrap_or(text)
        .trim_end()
        .strip_suffix('{')
}
