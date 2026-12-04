use std::time::Duration;

#[derive(Default)]
pub struct App {
    pub pattern: String,
    pub start: Option<Vec<String>>,
    pub delay: Duration,
    pub workspace: Option<usize>,
    pub silent: bool,
    pub floating: bool,
}

impl App {
    pub fn floats(apps: &[Self], id: &str) -> bool {
        apps.iter()
            .any(|app| app.floating && matches(&app.pattern, id))
    }

    pub fn placement<'a>(apps: &'a [Self], id: &str) -> Option<&'a Self> {
        apps.iter()
            .rev()
            .find(|app| (app.workspace.is_some() || app.silent) && matches(&app.pattern, id))
    }
}

pub(super) fn matches(pattern: &str, id: &str) -> bool {
    let literal = pattern.trim_matches('*');
    match (pattern.starts_with('*'), pattern.ends_with('*')) {
        (false, false) => id == literal,
        (true, false) => id.ends_with(literal),
        (false, true) => id.starts_with(literal),
        (true, true) => id.contains(literal),
    }
}

pub fn command_words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' if matches!(chars.peek(), Some('"' | '\\')) => word.push(chars.next().unwrap()),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
                continue;
            }
            c => word.push(c),
        }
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
