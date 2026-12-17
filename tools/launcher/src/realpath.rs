//! Non-strict `os.path.realpath`: resolve existing symlinks, keep missing parts lexically, and
//! leave a symlink loop unresolved, exactly like CPython's posixpath implementation.

use crate::py;
use std::collections::HashMap;

enum Part {
    Name(Vec<u8>),
    /// A symlink whose target parts precede this marker on the stack has been resolved.
    Resolved(Vec<u8>),
}

/// `os.path.realpath(value)`; relative input starts from the current directory.
pub fn realpath(value: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut rest: Vec<Part> = value
        .split(|byte| *byte == b'/')
        .rev()
        .map(|part| Part::Name(part.to_vec()))
        .collect();
    let mut path = if py::isabs(value) {
        b"/".to_vec()
    } else {
        py::cwd()?
    };
    let mut seen: HashMap<Vec<u8>, Option<Vec<u8>>> = HashMap::new();
    while let Some(part) = rest.pop() {
        let name = match part {
            Part::Resolved(link) => {
                seen.insert(link, Some(path.clone()));
                continue;
            }
            Part::Name(name) => name,
        };
        if name.is_empty() || name == b"." {
            continue;
        }
        if name == b".." {
            let cut = path.iter().rposition(|byte| *byte == b'/').unwrap_or(0);
            path.truncate(cut);
            if path.is_empty() {
                path.push(b'/');
            }
            continue;
        }
        let next = if path == b"/" {
            [&b"/"[..], &name].concat()
        } else {
            [&path[..], b"/", &name].concat()
        };
        let link = std::fs::symlink_metadata(py::path(&next))
            .is_ok_and(|meta| meta.file_type().is_symlink());
        if !link {
            path = next;
            continue;
        }
        if let Some(known) = seen.get(&next) {
            // A cached target, or an unresolved one: a loop stays as the link path.
            path = known.clone().unwrap_or(next);
            continue;
        }
        let Ok(target) = py::readlink(&next) else {
            path = next;
            continue;
        };
        if py::isabs(&target) {
            path = b"/".to_vec();
        }
        seen.insert(next.clone(), None);
        rest.push(Part::Resolved(next));
        rest.extend(
            target
                .split(|byte| *byte == b'/')
                .rev()
                .map(|part| Part::Name(part.to_vec())),
        );
    }
    Ok(path)
}
