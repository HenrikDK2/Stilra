//! Unix sockets in product code are bound through `stilra_os::private_socket` (mode 0600,
//! checked parent directory). A direct `bind` anywhere else needs a named exception.

use super::{code_lines, is_product, rust_sources};
use crate::common::Result;
use crate::common::rx::re;

const HELPER: &str = "libs/platform/os/api/src/private_socket.rs";

/// File, reason: sockets that must not be private.
const EXCEPTIONS: &[(&str, &str)] = &[(
    "packages/stilra-wm/xwayland/src/server.rs",
    "X11 sockets under /tmp/.X11-unix are shared with every X client by protocol",
)];

pub fn check() -> Result<Vec<String>> {
    let bind = re(r"\b(?:UnixListener|UnixDatagram)::(?:bind|bind_addr)\b");
    let mut problems = Vec::new();
    let mut used = vec![false; EXCEPTIONS.len()];

    for (name, text) in rust_sources(&["packages", "libs"])? {
        // Every alternative requires the literal ::bind. Skip splitting unrelated files.
        if !text.contains("::bind") || !is_product(name) || name == HELPER {
            continue;
        }

        let hits: Vec<usize> = code_lines(text)
            .filter(|(_, line)| bind.is_match(line))
            .map(|(number, _)| number)
            .collect();

        if let Some(index) = EXCEPTIONS.iter().position(|(file, _)| *file == name) {
            used[index] = !hits.is_empty();
        } else {
            problems.extend(hits.iter().map(|number| {
                format!("{name}:{number}: bind with stilra_os::private_socket (0600, parent check)")
            }));
        }
    }

    for ((file, _), used) in EXCEPTIONS.iter().zip(&used) {
        if !used {
            problems.push(format!("socket exception {file} binds nothing; remove it"));
        }
    }

    Ok(problems)
}
