use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use crate::Layout;

/// A user-defined menu action from `files { action ID { label = ..., command = ... } }`.
///
/// The command runs as an argument vector without a shell. `%f` is replaced by the item
/// path, `%d` by its containing folder, `%n` by its bare file name and `%%` by `%`. `%f` and
/// `%d` are absolute; put `--` before `%n` for tools that read a leading `-` as an option.
/// A path with
/// spaces or shell characters stays one argument. Without a target the current folder is
/// the item.
#[derive(Clone)]
pub struct Custom {
    pub id: String,
    pub label: String,
    argv: Vec<String>,
}

impl Custom {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            label: id.to_owned(),
            argv: Vec::new(),
        }
    }

    /// Applies one `action` block setting. Returns `false` for an unknown key or bad value.
    pub fn set(&mut self, key: &str, words: Vec<String>) -> bool {
        match key {
            "label" if !words.is_empty() => self.label = words.join(" "),
            "command" if !words.is_empty() => self.argv = words,
            _ => return false,
        }

        true
    }

    pub fn is_usable(&self) -> bool {
        !self.argv.is_empty()
    }

    /// The argument vector for `path`, and the working folder to start in.
    pub fn argv(&self, path: &Path, is_folder: bool) -> (Vec<OsString>, PathBuf) {
        let parent = path.parent().unwrap_or(path);
        let folder = if is_folder { path } else { parent };
        let argv = self
            .argv
            .iter()
            .map(|word| expand(word, path, parent))
            .collect();

        (argv, folder.to_owned())
    }
}

/// Applies one setting of `files { action ID { ... } }`, creating the action on first use.
pub fn apply_action_setting(actions: &mut Vec<Custom>, id: &str, key: &str, value: &str) -> bool {
    let words = stilra_config::command_words(value).unwrap_or_default();
    let index = actions
        .iter()
        .position(|action| action.id == id)
        .unwrap_or_else(|| {
            actions.push(Custom::new(id));
            actions.len() - 1
        });

    !id.is_empty() && actions[index].set(key, words)
}

/// Applies one setting of `files { menu { ... } }`.
pub fn apply_menu_setting(menu: &mut Layout, key: &str, value: &str) -> bool {
    stilra_config::command_words(value).is_ok_and(|words| menu.set(key, &words))
}

/// Drops actions without a command and returns `(missing_command_ids, unknown_menu_ids)`.
pub fn finish_actions(actions: &mut Vec<Custom>, menu: &Layout) -> (Vec<String>, Vec<String>) {
    let missing = actions
        .iter()
        .filter(|action| !action.is_usable())
        .map(|action| action.id.clone())
        .collect();

    actions.retain(Custom::is_usable);

    let unknown = menu
        .unknown(actions)
        .into_iter()
        .map(str::to_owned)
        .collect();
    (missing, unknown)
}

fn expand(word: &str, path: &Path, parent: &Path) -> OsString {
    let mut out = OsString::new();
    let mut chars = word.chars();
    let mut literal = String::new();

    while let Some(character) = chars.next() {
        if character != '%' {
            literal.push(character);
            continue;
        }

        let code = chars.next();

        let replacement: Option<&std::ffi::OsStr> = match code {
            Some('f') => Some(path.as_os_str()),
            Some('d') => Some(parent.as_os_str()),
            Some('n') => Some(path.file_name().unwrap_or(path.as_os_str())),
            _ => None,
        };

        out.push(&literal);
        literal.clear();

        match (replacement, code) {
            (Some(text), _) => out.push(text),
            (None, Some('%')) => out.push("%"),
            (None, Some(other)) => out.push(format!("%{other}")),
            (None, None) => out.push("%"),
        }
    }

    out.push(literal);

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_codes_without_splitting_spaces_or_shell_characters() {
        let mut action = Custom::new("x");
        let words = ["tool", "--file=%f", "%d", "%n%%", "%z"].map(String::from);
        assert!(action.set("command", words.to_vec()));
        let (argv, _) = action.argv(Path::new("/tmp/a b/$(x); c.txt"), false);
        assert_eq!(
            argv,
            [
                "tool",
                "--file=/tmp/a b/$(x); c.txt",
                "/tmp/a b",
                "$(x); c.txt%",
                "%z"
            ]
        );
    }

    #[test]
    fn rejects_empty_and_unknown_settings() {
        let mut action = Custom::new("x");
        assert!(!action.set("command", Vec::new()));
        assert!(!action.set("shell", vec!["true".into()]));
        assert!(!action.is_usable());
    }
}
