//! Line-level scanning shared by every configuration reader.

/// Returns `line` without its trailing `#` comment; `#` inside double quotes is kept.
///
/// ```text
/// use stilra_config::uncomment;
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
/// ```text
/// use stilra_config::uncomment_color_value;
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
/// ```text
/// use stilra_config::first_word;
///
/// assert_eq!(first_word("gap=4"), "gap");
/// assert_eq!(first_word("layout main {"), "layout");
/// ```
pub fn first_word(text: &str) -> &str {
    text.split(|character: char| character.is_whitespace() || character == '=' || character == '{')
        .next()
        .expect("a split yields at least one part")
}

/// Returns the header text before `{` when the (comment-free, trimmed) line opens a block.
/// A line ending in `}` opens and closes the block.
///
/// ```text
/// use stilra_config::block_header;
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

/// Splits the header of a block that can be about one monitor into its kind (`output`
/// or `wallpaper`) and the monitor's name, if it has one. A name with spaces, such as
/// make, model and serial, stands in double quotes, which are not part of the name.
/// `None` for the header of any other block.
///
/// ```text
/// use stilra_config::monitor_header;
///
/// assert_eq!(monitor_header("output"), Some(("output", None)));
/// assert_eq!(monitor_header("output DP-1"), Some(("output", Some("DP-1"))));
/// assert_eq!(
///     monitor_header("wallpaper \"ACM Wide 27 42\""),
///     Some(("wallpaper", Some("ACM Wide 27 42"))),
/// );
/// ```
pub fn monitor_header(header: &str) -> Option<(&str, Option<&str>)> {
    let header = header.trim();
    let (kind, name) = header
        .split_once(char::is_whitespace)
        .unwrap_or((header, ""));

    if !matches!(kind, "output" | "wallpaper") {
        return None;
    }

    let name = name.trim();

    if name.is_empty() {
        return Some((kind, None));
    }

    let bare = match name.strip_prefix('"') {
        Some(quoted) => quoted.strip_suffix('"')?,
        None if name.contains(char::is_whitespace) => return None,
        None => name,
    };

    (!bare.trim().is_empty() && !bare.contains('"')).then_some((kind, Some(bare)))
}

/// Iterates the direct settings in a top-level block.
///
/// ```text
/// let source = "wallpaper {\n color = #112233 # backdrop\n}\n";
/// assert_eq!(
///     stilra_config::block_settings(source, "wallpaper").next(),
///     Some(("color", "#112233")),
/// );
/// ```
pub fn block_settings<'a>(
    source: &'a str,
    name: &'a str,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    selected_settings(source, move |header| (header.trim() == name).then_some(()))
        .map(|((), key, value)| (key, value))
}

/// Iterates the direct settings of every `kind` block (see [`monitor_header`]) as the
/// monitor the block names, key and value. The shared block names none.
///
/// ```text
/// let source = "wallpaper {\n mode = fit\n}\nwallpaper DP-1 {\n mode = tile\n}\n";
/// assert_eq!(
///     stilra_config::monitor_block_settings(source, "wallpaper").collect::<Vec<_>>(),
///     [(None, "mode", "fit"), (Some("DP-1"), "mode", "tile")],
/// );
/// ```
pub fn monitor_block_settings<'a>(
    source: &'a str,
    kind: &'a str,
) -> impl Iterator<Item = (Option<&'a str>, &'a str, &'a str)> {
    selected_settings(source, move |header| {
        monitor_header(header)
            .filter(|(found, _)| *found == kind)
            .map(|(_, monitor)| monitor)
    })
}

/// The direct settings of the top-level blocks whose header `select` accepts, each with
/// what `select` returned for its block.
fn selected_settings<'a, T: Copy>(
    source: &'a str,
    select: impl Fn(&'a str) -> Option<T>,
) -> impl Iterator<Item = (T, &'a str, &'a str)> {
    let mut depth = 0usize;
    let mut selected = None;

    source.lines().filter_map(move |line| {
        let line = uncomment_color_value(line).trim();

        if let Some(header) = block_header(line) {
            if depth == 0 {
                selected = select(header);
            }

            depth += usize::from(!line.ends_with('}'));
        } else if line == "}" {
            depth = depth.saturating_sub(1);
        } else if depth == 1
            && let Some(block) = selected
        {
            return line
                .split_once('=')
                .map(|(key, value)| (block, key.trim(), value.trim()));
        }

        None
    })
}

/// Visit nonempty entries in source order with the current nested block path.
/// The path is borrowed for this call. The [crate::Word] retains its original line,
/// even for malformed entries, so the caller can diagnose them or skip them.
/// This uses [uncomment]. Use [block_settings] for direct color settings.
///
/// ```
/// let mut found = None;
/// stilra_config::visit_entries("files {\n keys {\n F5 = reload\n }\n}", |path, entry| {
///     if path == ["files", "keys"] {
///         found = entry.setting();
///     }
/// });
/// assert_eq!(found, Some(("F5", "reload")));
/// ```
/// Returns whether all opening and closing blocks balanced.
pub fn visit_entries<'a>(
    source: &'a str,
    mut visit: impl FnMut(&[&'a str], crate::Word<'a>),
) -> bool {
    let mut balanced = true;
    let mut blocks = Vec::new();
    for (index, raw) in source.lines().enumerate() {
        let text = uncomment(raw).trim();
        if let Some(header) = block_header(text) {
            if !text.ends_with('}') {
                blocks.push(header.trim());
            }
        } else if text == "}" {
            balanced &= blocks.pop().is_some();
        } else if !text.is_empty() {
            let line = crate::Line {
                number: index + 1,
                source: raw,
            };
            visit(&blocks, crate::Word { line, text });
        }
    }
    balanced && blocks.is_empty()
}

impl<'a> crate::Word<'a> {
    /// Split a setting once, preserving embedded equals signs and quoted values.
    pub fn setting(self) -> Option<(&'a str, &'a str)> {
        let (key, value) = self.text.split_once('=')?;
        Some((key.trim(), value.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_scopes_keep_order_comments_and_invalid_line_locations() {
        let source = "}\nfiles {\n action test { }\n keys {\n  F2 = \"a=#b\" # note\n }\n  bad # syntax\n}\nterminal=foot";
        let mut entries = Vec::new();
        visit_entries(source, |path, word| entries.push((path.to_vec(), word)));
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].0, ["files", "keys"]);
        assert_eq!(entries[0].1.setting(), Some(("F2", "\"a=#b\"")));
        assert_eq!(entries[1].0, ["files"]);
        assert!(entries[1].1.setting().is_none());
        let diagnostic = entries[1].1.error("invalid", "key = value");
        assert_eq!((diagnostic.line, diagnostic.column), (7, 3));
        assert_eq!(diagnostic.source, "  bad # syntax");
        assert!(entries[2].0.is_empty());
        assert_eq!(entries[2].1.setting(), Some(("terminal", "foot")));
    }
}
