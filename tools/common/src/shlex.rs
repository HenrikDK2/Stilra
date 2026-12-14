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
