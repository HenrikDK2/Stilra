//! File content digests, hashed on every core (the compiler sysroot is large).

use crate::sha256::Sha256;
use crate::{Error, os_error, py};
use std::io::Read;

/// SHA-256 of one file's bytes.
pub fn file(path: &[u8]) -> std::io::Result<String> {
    let mut source = std::fs::File::open(py::path(path))?;
    let mut hasher = Sha256::default();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let count = source.read(&mut buffer)?;
        if count == 0 {
            return Ok(hasher.hex());
        }
        hasher.update(&buffer[..count]);
    }
}

/// Digests of `(slot, path)` pairs; the first error in input order wins.
pub fn files(paths: &[(usize, Vec<u8>)]) -> Result<Vec<(usize, String)>, Error> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(paths.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut results: Vec<Option<std::io::Result<String>>> = Vec::new();
    results.resize_with(paths.len(), || None);
    let slots = std::sync::Mutex::new(&mut results);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((_, path)) = paths.get(index) else {
                        return;
                    };
                    let digest = file(path);
                    slots
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)[index] = Some(digest);
                }
            });
        }
    });
    let mut out = Vec::with_capacity(paths.len());
    for ((slot, path), result) in paths.iter().zip(results) {
        match result {
            Some(Ok(digest)) => out.push((*slot, digest)),
            Some(Err(error)) => return Err(os_error(&error, path)),
            None => return Err(Error::Fail("digest worker stopped".into())),
        }
    }
    Ok(out)
}
