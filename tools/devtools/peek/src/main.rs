//! `peek`: read code and docs in small pieces. Every answer is capped and says what it cut.

mod files;
mod find;
mod items;
mod lex;
mod markdown;
mod outline;
mod symbol;
mod uses;

use std::io::Write as _;
use std::process::ExitCode;

const HELP: &str = "\
peek: read code and docs in small pieces. Output is capped and says what it cut.
  outline PATH          items with line spans      peek outline crates/core/src/world.rs
  symbol NAME           source of a definition     peek symbol World::step
  uses NAME             lines that name it         peek uses step
  find TERMS...         ranked symbols, headings   peek find chunk mesh
  section FILE HEADING  one Markdown section       peek section docs/vision.md Goals
NAME is name, Type::name or file.rs:name. Exit: 0 found, 1 not found, 2 error.";

fn dispatch(args: &[String]) -> Result<(String, u8), String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["--help" | "-h" | "help"] => Ok((HELP.to_string(), 0)),
        ["outline", path] => outline::outline(path),
        ["symbol", name] => symbol::symbol(name),
        ["uses", name] => uses::uses(name),
        ["find", _, ..] => find::find(&args[1..]),
        ["section", file, heading @ ..] if !heading.is_empty() => {
            markdown::section(file, &heading.join(" "))
        }
        _ => Err(format!("unknown or incomplete command\n{HELP}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (text, code) = dispatch(&args).unwrap_or_else(|error| (format!("peek: {error}"), 2));
    let mut out = std::io::stdout().lock();
    match writeln!(out, "{text}") {
        // A closed pipe (`peek ... | head`) is not a failure.
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => ExitCode::from(2),
        _ => ExitCode::from(code),
    }
}
