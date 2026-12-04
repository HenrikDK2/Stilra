//! SPA POD codec (`spa/include/spa/pod/pod.h`, `builder.h`, `parser.h`).
//!
//! Encode with [`Builder`] into a caller-owned buffer. Decode with
//! [`Pod::parse`]: a zero-copy view that validates the whole tree up
//! front and fails closed on any malformed input; afterwards accessors
//! check types only and iterators yield plain items.
//!
//! Supported types are those of [`Type`]: everything video format
//! negotiation and client-node messages use. Bitmap, Sequence and Pointer
//! pods are rejected. Array and Choice elements must be fixed-size
//! scalars.

mod builder;
mod containers;
mod dict;
mod fields;
pub mod ids;
mod parse;
mod value;
mod view;

pub use builder::{Builder, Frame};
pub use containers::{Array, Choice, Elements, Object, Prop, Props};
pub use dict::{Dict, DictIter};
pub use fields::Fields;
pub use value::{ChoiceKind, Element, Fraction, Id, Rectangle, Type};
pub use view::Pod;

/// Maximum container nesting (Struct, Object, Array, Choice) the decoder
/// accepts and the builder produces.
pub const MAX_DEPTH: usize = 16;

/// Maximum body size of one pod (`SPA_POD_MAX_SIZE`).
pub const MAX_POD_SIZE: usize = 1 << 20;

/// Maximum dict items (`MAX_DICT` in
/// `src/modules/module-protocol-native/connection.h`).
pub const MAX_DICT_ITEMS: usize = 1024;
