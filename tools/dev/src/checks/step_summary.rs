//! The GitHub step summary: reports append to it when it exists, else print.

use std::io::Write;

/// Append `text` to the file named by `GITHUB_STEP_SUMMARY`, if the variable is set and not empty.
/// Returns false when it is unset.
pub fn append(text: &str) -> Result<bool, String> {
    let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY").filter(|path| !path.is_empty()) else {
        return Ok(false);
    };
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)
        .map_err(|error| format!("{}: {error}", path.to_string_lossy()))?;
    file.write_all(text.as_bytes())
        .map_err(|error| format!("{}: {error}", path.to_string_lossy()))?;

    Ok(true)
}

/// Append to the step summary, or print to stdout when there is none.
pub fn publish(text: &str) -> Result<(), String> {
    if !append(text)? {
        print!("{text}");
    }

    Ok(())
}
