//! Generated from the Python `spanmap.py` tables (S12E port); maintained here from now on.

mod spans_head;
mod spans_tail;
mod tokens;

use spans_head::HEAD;
use spans_tail::TAIL;

pub use tokens::TOKENS;

/// `(name, kind, stage, entry points (file, function))`.
pub type Span = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// `spanmap.py` `SPANS`: [`HEAD`] then [`TAIL`].
pub const SPANS: &[Span] = &join::<{ HEAD.len() + TAIL.len() }>(HEAD, TAIL);

/// `head` followed by `tail` as one array (`N` is their combined length).
const fn join<const N: usize>(head: &[Span], tail: &[Span]) -> [Span; N] {
    let mut joined = [head[0]; N];
    let mut index = 0;

    while index < N {
        joined[index] = if index < head.len() {
            head[index]
        } else {
            tail[index - head.len()]
        };
        index += 1;
    }

    joined
}

/// Events a future wm build may emit: used when present, else listed as missing evidence.
pub const OPTIONAL: &[(&str, &str)] = &[
    (
        "focus-change",
        "arg0 previous surface, arg1 new surface, arg2 cause (0 keyboard, 1 pointer, 2 other)",
    ),
    (
        "window-grab",
        "span: arg0 window id, arg1 mode (0 move, 1 resize), arg2 surface; covers the drag",
    ),
    (
        "frame-paint-area",
        "instant: arg0 frame id, arg1 painted pixels, arg2 damaged pixels, arg3 output id",
    ),
    (
        "commit-copy",
        "span: arg0 surface, arg1 bytes written after row-diff, arg2 declared damage pixels, \
         arg3 path (0 shm, 1 dmabuf)",
    ),
];

/// Token ranges: `(first, end exclusive, name prefix, file)`; the name adds the offset.
pub const FAMILIES: &[(u64, u64, &str, &str)] = &[
    (
        18014398509481984,
        36028797018963968,
        "evdev input device slot",
        "packages/wm/wm/src/backend/kms/hotplug.rs",
    ),
    (
        72057594037927936,
        72057594037927952,
        "fake input device",
        "packages/wm/wm/src/input/input_devices/source.rs",
    ),
    (
        2305843009213693952,
        4611686018427387904,
        "security-context listener",
        "packages/wm/wm/src/handlers/session/security_context.rs",
    ),
    (
        9223372036854775808,
        18446744073709551614,
        "xwayland selection transfer",
        "packages/wm/wm-xwayland/src/selection.rs",
    ),
];
