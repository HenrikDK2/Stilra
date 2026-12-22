//! The `cargo nextest run` commands in the shell text of a workflow.

use super::Test;

const RUN: &str = "cargo nextest run";

#[derive(Default)]
pub struct Command {
    /// Line of the workflow it starts on, from 1.
    pub line: usize,
    pub filter: Option<String>,
    /// Empty when it names none, or by a variable: then any package counts.
    packages: Vec<String>,
    /// `lib`, `bin NAME`, `test NAME`; empty selects every program.
    targets: Vec<String>,
    ignored: bool,
}

impl Command {
    pub fn selects(&self, test: &Test) -> bool {
        let target = || match test.kind.as_str() {
            "lib" | "proc-macro" => "lib".to_owned(),
            kind => format!("{kind} {}", test.binary),
        };

        (self.packages.is_empty() || self.packages.contains(&test.package))
            && (self.targets.is_empty() || self.targets.contains(&target()))
            && (self.ignored || !test.ignored)
    }

    fn parse(line: usize, words: Vec<String>) -> Self {
        let mut command = Self {
            line,
            ..Self::default()
        };
        let unknown = words.iter().any(|word| word.starts_with('$'));
        let mut words = words.into_iter();

        while let Some(word) = words.next() {
            match word.as_str() {
                "-p" | "--package" => command.packages.extend(words.next()),
                "-E" | "--filterset" => command.filter = words.next(),
                "--lib" => command.targets.push("lib".into()),
                "--bin" | "--test" => {
                    let name = words.next().unwrap_or_default();
                    command.targets.push(format!("{} {name}", &word[2..]));
                }
                "--run-ignored" => command.ignored = words.next().is_some(),
                "--features" | "--success-output" | "-j" => drop(words.next()),
                _ => {}
            }
        }

        if unknown {
            command.packages.clear();
        }

        command
    }
}

/// The words of the shell command that `text` starts with, up to its end or its first
/// redirection. A quoted word may span lines.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.next_if_eq(&'\n').is_some() => words.extend(word.take()),
            '\'' | '"' => {
                let quoted: String = chars.by_ref().take_while(|next| *next != c).collect();
                word.get_or_insert_default().push_str(&quoted);
            }
            '\n' | '|' | ';' | '&' | '>' => break,
            c if c.is_whitespace() => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }

    words.extend(word);

    words
}

pub fn commands(workflow: &str) -> Vec<Command> {
    workflow
        .match_indices(RUN)
        .map(|(start, _)| {
            let line = workflow[..start].matches('\n').count() + 1;

            Command::parse(line, words(&workflow[start + RUN.len()..]))
        })
        .collect()
}
