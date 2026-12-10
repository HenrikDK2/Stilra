//! ctx: deterministic code retrieval. Minimum sufficient code for a decision; source one step away.
//!
//!     ctx find TERMS...            ranked files with their best symbols (path start-end)
//!     ctx show NAME                one item's source + parent, siblings, callees
//!     ctx outline FILE|DIR|CRATE   items with spans (crate/dir: public items only)
//!     ctx impact NAME|FILE         definitions, callers, tests, crates, journey cases
//!     ctx pack TASK... [--budget N] best code for a task under N tokens (default 2000)
//!     ctx index                    parse the tree and print index stats
//!
//! NAME is `name`, `Type::name` or `path/suffix.rs:name`. The index is rebuilt from the working
//! tree on every call (edits and new files are seen immediately); only the git co-change table and
//! cached, in `.target/ctx`, as are the per-file facts (reused while mtime and size match).

use super::args::Args;
use super::{ctx_cmds, ctx_history, ctx_impact, ctx_index, ctx_pack};
use crate::common::{Result, repo};
use std::process::ExitCode;
use std::time::Instant;

const USAGE: &str = "usage: ctx {find,show,outline,impact,pack,index} ...";

fn dispatch(command: &str, rest: &[String]) -> Result<(String, i32)> {
    let started = Instant::now();
    let args = Args::parse(rest, &["-k", "--limit", "--budget"], &[])?;
    let positional = &args.positional;
    let root = repo::root();
    // Co-change history loads while the index does.
    let wanted = matches!(command, "find" | "impact" | "pack");
    let early = wanted.then(|| std::thread::spawn(move || ctx_history::ensure(repo::root())));
    let (view, parsed) = ctx_index::ensure(root)?;
    let history = move || match early {
        Some(handle) => handle
            .join()
            .unwrap_or_else(|_| Err("ctx: co-change history failed".to_string())),
        None => ctx_history::ensure(repo::root()),
    };

    let need = |what: &str| {
        positional.first().cloned().ok_or_else(|| {
            format!("ctx {command}: error: the following arguments are required: {what}")
        })
    };

    let answer = match command {
        "find" => {
            need("terms")?;
            let limit = args.number("-k", 10)?;

            Ok((
                ctx_cmds::find(&view, &positional.join(" "), Some(&history()?), limit),
                0,
            ))
        }
        "show" => Ok(ctx_cmds::show(&view, &need("name")?)),
        "outline" => {
            let target = need("target")?;
            let limit = args.number("--limit", 6144)?;

            Ok(ctx_cmds::outline(
                &view,
                target.trim_end_matches('/'),
                limit,
            ))
        }
        "impact" => Ok(ctx_impact::impact(
            &view,
            &need("target")?,
            Some(&history()?),
        )),
        "pack" => {
            need("task")?;
            let budget = args.number("--budget", 2000)?;

            Ok((
                ctx_pack::pack(&view, &positional.join(" "), budget, Some(&history()?)).0,
                0,
            ))
        }
        "index" => Ok((
            format!(
                "{} files, {} symbol terms; parsed={parsed} changed={parsed} \
                 rehashed=0 removed=0; {:.2}s",
                view.paths.len(),
                ctx_index::symbol_term_count(&view),
                started.elapsed().as_secs_f64()
            ),
            0,
        )),
        other => Err(format!("{USAGE}\nctx: error: invalid choice: '{other}'")),
    };

    // The process ends right after the answer is printed: skip freeing the index.
    std::mem::forget(view);

    answer
}

pub fn run(args: &[String]) -> ExitCode {
    let Some((command, rest)) = args.split_first() else {
        eprintln!("{USAGE}\nctx: error: the following arguments are required: command");
        return ExitCode::from(2);
    };

    match dispatch(command, rest) {
        Ok((text, code)) => {
            println!("{text}");

            ExitCode::from(u8::try_from(code).unwrap_or(1))
        }
        Err(message) => {
            eprintln!("{message}");

            ExitCode::from(2)
        }
    }
}
