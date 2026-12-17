//! Profile bundle writers that need no `State`: the frame timeline, process memory snapshot,
//! the off-loop file writer, the `opt!` switch counter table, allocator trim and the profiler thread retention rule.

pub mod frames;
pub mod gauges;
pub mod memory;
pub mod offload;
pub mod opt;
pub mod private;
pub mod retention;
pub mod trim;

#[cfg(test)]
mod scored;
