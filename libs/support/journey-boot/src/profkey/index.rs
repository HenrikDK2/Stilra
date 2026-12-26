use std::io;
pub(super) fn validate_index(index: &str, status: &str, names: &str) -> io::Result<()> {
    let status = stilra_json::parse(status.as_bytes())?;
    let rows = stilra_json::parse(index.as_bytes())?;
    let mut seen = std::collections::BTreeSet::new();
    let mut members = std::collections::BTreeMap::new();
    for path in names.lines() {
        if let Some((_, file)) = path.rsplit_once("/session-segments/") {
            *members.entry(file).or_insert(0usize) += 1;
        }
    }

    let valid = rows.items().iter().all(|row| {
        let Some(file) = row.path("file").as_str() else {
            return false;
        };

        file.ends_with(".seg")
            && !file.contains('/')
            && seen.insert(file)
            && row
                .path("first_ns")
                .as_i128()
                .zip(row.path("last_ns").as_i128())
                .is_some_and(|(a, b)| a <= b)
            && row.path("bytes").as_i64().is_some_and(|n| n > 0)
            && row.path("samples").as_i64().is_some_and(|n| n > 0)
            && members.get(file) == Some(&1)
    });
    if !valid
        || seen.is_empty()
        || status.path("enabled").as_bool() != Some(true)
        || status.path("segments").as_i64() != Some(seen.len() as i64)
    {
        return Err(io::Error::other(format!(
            "session zip incomplete: {status:?}"
        )));
    }
    Ok(())
}
