//! EWMH/ICCCM helpers: atom table, window manager protocol messages and
//! decoded window metadata properties.
use super::*;

mod atoms;
mod ewmh;
mod metadata;

pub use atoms::Atoms;
pub use metadata::{Metadata, Words};

/// Atoms predefined by the X11 protocol, used as property types.
const ATOM_ATOM: u32 = 4;
const ATOM_CARDINAL: u32 = 6;
const ATOM_STRING: u32 = 31;
const ATOM_WINDOW: u32 = 33;

/// StructureNotify event mask, used when announcing the manager selection.
const EVENT_MASK_STRUCTURE_NOTIFY: u32 = 1 << 17;

/// Property data formats in bits per unit.
const FORMAT_BYTES: u8 = 8;
const FORMAT_WORDS: u8 = 32;
