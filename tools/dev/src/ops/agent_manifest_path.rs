//! Confine context ledgers to repository-local scratch paths and publish atomically.

use crate::common::{Result, repo};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const DIRECTORY: &str = ".target/agent-context/";

fn component(path: &Path, directory: bool, create: bool) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound && !directory => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound && create => {
            if let Err(error) = std::fs::create_dir(path)
                && error.kind() != ErrorKind::AlreadyExists
            {
                return Err(format!("agent context: manifest directory: {error}"));
            }

            std::fs::symlink_metadata(path)
                .map_err(|error| format!("agent context: manifest directory: {error}"))?
        }
        Err(error) => return Err(format!("agent context: manifest path: {error}")),
    };

    if metadata.file_type().is_symlink() {
        return Err(format!(
            "agent context: manifest path cannot traverse a symlink: {}",
            path.display()
        ));
    }

    if (directory && !metadata.is_dir()) || (!directory && !metadata.is_file()) {
        return Err(format!(
            "agent context: manifest path has the wrong file type: {}",
            path.display()
        ));
    }

    Ok(())
}

fn checked(value: &str, create: bool) -> Result<PathBuf> {
    let parts: Vec<&str> = value.split('/').collect();

    if !value.starts_with(DIRECTORY)
        || value.contains(['\\', ':'])
        || value.chars().any(char::is_control)
        || parts.iter().any(|part| matches!(*part, "" | "." | ".."))
    {
        return Err(format!(
            "agent context: manifest path must be repository-relative under {DIRECTORY}"
        ));
    }

    let mut path = repo::root().to_path_buf();

    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        component(&path, index + 1 < parts.len(), create)?;
    }

    Ok(path)
}

pub(super) fn read(value: &str) -> Result<String> {
    std::fs::read_to_string(checked(value, false)?)
        .map_err(|error| format!("agent context: manifest {value}: {error}"))
}

fn temporary(output: &Path) -> Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);

    for _ in 0..32 {
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            output.with_file_name(format!(".manifest-{}-{sequence}.tmp", std::process::id()));

        if path == output {
            continue;
        }

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("agent context: stage manifest: {error}")),
        }
    }

    Err("agent context: could not reserve a temporary manifest".into())
}

pub(super) struct Pending {
    temporary: Option<PathBuf>,
    output: PathBuf,
    relative: String,
}

impl Pending {
    pub fn stage(value: &str, body: &str) -> Result<Self> {
        let output = checked(value, true)?;
        let (temporary, mut file) = temporary(&output)?;
        let pending = Self {
            temporary: Some(temporary),
            output,
            relative: value.to_string(),
        };
        file.write_all(body.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("agent context: stage manifest: {error}"))?;
        Ok(pending)
    }

    pub fn publish(mut self) -> Result<()> {
        checked(&self.relative, false)?;
        let temporary = self
            .temporary
            .as_ref()
            .ok_or("agent context: manifest was already published")?;
        component(temporary, false, false)?;
        std::fs::rename(temporary, &self.output)
            .map_err(|error| format!("agent context: publish manifest: {error}"))?;
        self.temporary = None;
        Ok(())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = &self.temporary {
            let _ = std::fs::remove_file(path);
        }
    }
}
