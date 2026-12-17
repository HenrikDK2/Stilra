//! Owning file of a ledger entry: a repo path, or `external: kernel/driver/client (detail)`.

const REPO_ROOTS: [&str; 3] = ["packages/", "libs/", "tools/"];

/// `detail` is a source path, module or subsystem name from a capture row.
pub fn map(detail: &str) -> String {
    let path = detail.split(':').next().unwrap_or(detail);
    for root in REPO_ROOTS {
        if let Some(at) = path.find(root)
            && !path.contains("/.cargo/registry/")
        {
            return path[at..].to_owned();
        }
    }
    let lower = detail.to_ascii_lowercase();
    let class = if lower.contains("kernel") || lower.contains("vmlinux") || lower.starts_with("[k")
    {
        "kernel"
    } else if [
        "vulkan", "mesa", "libgl", "nvidia", "radv", "lvp", "libdrm", "amdgpu", "i915",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        "driver"
    } else {
        "client"
    };
    let detail = if detail.is_empty() { "unknown" } else { detail };
    format!("external: {class} ({detail})")
}

/// Package of a repo path: the owning crate directory (`packages/a/b`, `libs/a/b`, `tools/a`).
pub fn package(file: &str) -> String {
    let depth = if file.starts_with("tools/") { 2 } else { 3 };
    let parts: Vec<&str> = file.split('/').collect();
    if file.starts_with("external") || !REPO_ROOTS.iter().any(|r| file.starts_with(r)) {
        return "external".to_owned();
    }
    parts[..depth.min(parts.len())].join("/")
}
