# Untrusted input and files

Treat every Wayland client, IPC/D-Bus peer, file, URI, and path as hostile. Every item needs a test that fails if the guard is removed.

- **No check-then-use (TOCTOU).** Act through directory handles opened with `O_NOFOLLOW`, never by path twice (especially Files share-guard, thumbnails, caches). *Test:* swap path to symlink between steps -> nothing outside root changes.
- **No silent overwrites.** Use `RENAME_NOREPLACE`. *Test:* existing target -> rename fails, bytes intact.
- **Capped client/peer memory.** Cap Wayland/IPC connections, pending messages, SHM sizes, D-Bus bodies, and PipeWire frames. *Test:* send `cap + 1` -> extra refused, memory flat.
- **Checked arithmetic.** Use checked math for buffer offsets, strides, `width * height * bpp`, casts, and sums. *Test:* `u32::MAX`, `usize::MAX - 1`, valid offset + huge length.
- **Cheap checks first.** Validate lengths, versions, credentials, and permissions (Polkit, portal, `0700` runtime dirs) before decoding, decompression, or allocation. *Test:* invalid caller rejected at constant cost.
- **No ignored errors.** Never use `let _ =`, `.ok()`, or `unwrap_or` on IO, IPC, or parser results. *Test:* inject failure -> caller sees it.
- **Hostile parsers.** Cover Wayland/IPC/D-Bus, themes, desktop entries, MIME, images/SVGs. *Test:* empty, truncated, 1 byte over limit, duplicate/unknown fields, random bytes -> `Err`, never panic or hang.
- **Safe names/paths.** Reject `..`, absolute paths, empty names, separators, NUL, and overlong names before touching disk.
- **Atomic writes.** Write temp file in same dir, `fsync`, rename. *Test:* kill after each step -> old or new file is whole.

**Siblings:** list every other client, IPC, D-Bus, or file input of the same kind checked.
