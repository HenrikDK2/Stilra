//! Single-file fallback for applications packaged independently of Files.
use super::{
    Command, Mode, OsString, OsStringExt, Path, PathBuf, PendingPicker, PickerOutcome,
    PickerRequest, Reply, io,
};

impl PickerRequest {
    /// Prefer the native picker. Only a missing Files executable permits the
    /// caller's bundled Zenity to handle a single-file request.
    pub fn spawn_with_zenity_fallback(&self, zenity: &Path) -> io::Result<PendingPicker> {
        self.files_or_zenity(crate::executable("stilra-files").as_deref(), zenity)
    }

    fn files_or_zenity(&self, files: Option<&Path>, zenity: &Path) -> io::Result<PendingPicker> {
        if let Some(files) = files {
            return self.spawn_with(files);
        }
        if self.mode != Mode::Single {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut command = Command::new(zenity);
        let mut folder = OsString::from("--filename=");
        folder.push(self.initial.join(""));
        command.arg("--file-selection").arg(folder);
        // Do not restrict the initial view to the first format.
        command.arg("--file-filter=All files | *");
        for kind in &self.types {
            if !kind.extensions.is_empty() {
                let patterns = kind.extensions.join(" *.");
                command.arg(format!("--file-filter={} | *.{patterns}", kind.label));
            }
        }
        PendingPicker::launch(command, Reply::Zenity)
    }
}

pub(super) fn finish(
    status: std::process::ExitStatus,
    mut bytes: Vec<u8>,
) -> io::Result<PickerOutcome> {
    if status.code() == Some(1) {
        return Ok(PickerOutcome::Cancelled);
    }
    if !status.success() {
        return Err(io::Error::other(format!("Zenity exited with {status}")));
    }
    // Single selection appends one LF. Every other byte belongs to the path.
    if bytes.pop() != Some(b'\n') || !bytes.starts_with(b"/") || bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Zenity selection",
        ));
    }
    Ok(PickerOutcome::Selected(vec![PathBuf::from(
        OsString::from_vec(bytes),
    )]))
}

#[cfg(test)]
mod tests;
