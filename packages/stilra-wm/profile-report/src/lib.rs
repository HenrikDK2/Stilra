//! Profile bundle writers that need no `State`: the frame timeline, process memory snapshot,
//! the off-loop file writer, allocator trim and the profiler thread retention rule.

pub mod frames;
pub mod memory;
pub mod offload;
pub mod private;
pub mod retention;
pub mod trim;
