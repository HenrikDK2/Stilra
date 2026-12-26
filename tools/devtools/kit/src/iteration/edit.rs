//! A changing object-file value or a real function-body edit in a scratch checkout.

use crate::changed;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Edit {
    pub package: String,
    pub source: String,
    file: PathBuf,
    text: String,
    offset: Option<usize>,
}

/// Accept a unique ordinary one-line Rust signature, never an approximate match.
fn body(text: &str, name: &str) -> Result<usize, String> {
    let mut offset = 0;
    let mut found = None;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        let signature = line.trim();
        let signature = signature
            .strip_prefix("pub ")
            .or_else(|| {
                signature
                    .strip_prefix("pub(")?
                    .split_once(") ")
                    .map(|(_, rest)| rest)
            })
            .unwrap_or(signature);
        if signature
            .strip_prefix("fn ")
            .and_then(|s| s.strip_prefix(name))
            .is_some_and(|s| s.starts_with('('))
            && signature.ends_with('{')
        {
            if found.is_some() {
                return Err(format!("ambiguous function {name}"));
            }

            found = Some(offset);
        }
    }
    found.ok_or_else(|| format!("expected one fn {name}(...) ... {{ line"))
}

impl Edit {
    pub fn open(copy: &Path, files: &crate::mutate::Files, spec: &str) -> Result<Self, String> {
        let read = |file: &str| fs::read_to_string(copy.join(file)).ok();
        let (package, source, function) = if let Some((file, name)) = spec.rsplit_once(':') {
            if !files.contains(Path::new(file))
                || !file.ends_with(".rs")
                || name.is_empty()
                || file.starts_with("tools/devtools/")
            {
                return Err(format!(
                    "use --body with a workspace source and function, got {spec}"
                ));
            }

            let package =
                changed::owner(file, "", read).ok_or_else(|| format!("no package owns {file}"))?;
            (package, file.to_owned(), Some(name))
        } else {
            let folder = files
                .iter()
                .filter_map(|path| path.to_str())
                .filter(|file| {
                    file.ends_with("/Cargo.toml") && !file.starts_with("tools/devtools/")
                })
                .find(|file| {
                    read(file)
                        .as_deref()
                        .and_then(changed::package_name)
                        .as_deref()
                        == Some(spec)
                })
                .and_then(|file| file.strip_suffix("/Cargo.toml"))
                .ok_or_else(|| format!("unknown workspace package {spec}"))?;
            let source = ["lib", "main"]
                .map(|target| format!("{folder}/src/{target}.rs"))
                .into_iter()
                .find(|file| files.contains(Path::new(file)))
                .ok_or_else(|| {
                    format!("no src/lib.rs or src/main.rs for {spec}, use --body FILE:FUNCTION")
                })?;
            (spec.to_owned(), source, None)
        };

        let base = copy.canonicalize().map_err(|error| error.to_string())?;
        let file = copy
            .join(&source)
            .canonicalize()
            .map_err(|error| format!("{source}: {error}"))?;
        if !file.starts_with(&base) {
            return Err(format!("{source} resolves outside the scratch checkout"));
        }

        let text = fs::read_to_string(&file).map_err(|e| format!("{source}: {e}"))?;
        let offset = function.map(|name| body(&text, name)).transpose()?;
        Ok(Self {
            package,
            source,
            file,
            text,
            offset,
        })
    }

    fn write(&self, text: &str) -> Result<(), String> {
        fs::write(&self.file, text).map_err(|e| format!("{}: {e}", self.file.display()))
    }

    /// Warm once without the edit. The real checkout never needs restoration.
    pub fn measure<T>(
        &self,
        runs: usize,
        mut run: impl FnMut() -> Result<T, String>,
    ) -> Result<(T, Vec<T>), String> {
        let warm = run()?;
        let mut samples = Vec::new();
        let measured = (|| {
            for stamp in 1..=runs {
                let mut text = self.text.clone();
                if let Some(offset) = self.offset {
                    let line = format!("    ::std::hint::black_box({stamp}_u64);\n");
                    text.insert_str(offset, &line.repeat(1 + (stamp - 1) % 2));
                } else {
                    text.push_str(&format!(
                        "\n#[used] static ITERATION_PROBE: u64 = {stamp};\n"
                    ));
                }

                self.write(&text)?;
                samples.push(run()?);
            }
            Ok::<_, String>((warm, samples))
        })();
        self.write(&self.text)?;
        measured
    }
}
