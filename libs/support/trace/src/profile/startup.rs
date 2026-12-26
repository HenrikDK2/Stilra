//! Startup phase marks for `just bench-stress --startup`: one line per mark appended to the
//! file named by `STILRA_STARTUP_MARKS`. Without the variable a mark costs one cached check.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};
use stilra_sys::scheduling::process_cpu_ns;
use stilra_sys::time::monotonic_ns;
use stilra_sys_profiling::instructions::user_instructions;

#[derive(Default)]
struct Marks {
    file: Option<File>,
    seen: Vec<(String, u64)>,
}

pub(super) fn record(name: &str, tag: Option<u64>) -> bool {
    static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    static MARKS: Mutex<Marks> = Mutex::new(Marks {
        file: None,
        seen: Vec::new(),
    });
    let Some(path) = PATH.get_or_init(|| std::env::var_os("STILRA_STARTUP_MARKS").map(Into::into))
    else {
        return true;
    };

    let mut marks = MARKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Err(error) = marks.append(path, name, tag) {
        marks.file = None;
        eprintln!("startup mark {name} at {} failed: {error}", path.display());
        return false;
    }
    true
}

impl Marks {
    fn append(
        &mut self,
        path: &std::path::Path,
        name: &str,
        id: Option<u64>,
    ) -> std::io::Result<()> {
        if id.is_some_and(|id| self.seen.iter().any(|(n, t)| n == name && *t == id)) {
            return Ok(());
        }

        let file = match &mut self.file {
            Some(file) => file,
            None => self
                .file
                .insert(OpenOptions::new().append(true).create(true).open(path)?),
        };

        let instructions =
            user_instructions().map_or_else(|| "-".to_owned(), |count| count.to_string());
        let tag = id.map_or_else(String::new, |tag| format!("#{tag}"));
        let line = format!(
            "{name}{tag} {} {} {instructions}\n",
            monotonic_ns(),
            process_cpu_ns()
        );

        file.write_all(line.as_bytes())?;
        if let Some(id) = id {
            self.seen.push((name.to_owned(), id));
        }
        Ok(())
    }
}
