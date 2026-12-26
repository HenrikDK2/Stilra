//! Shared integration binary. Nextest still runs each case in its own process.

mod frame;
mod meta;
mod pod_garbage;
mod pod_golden;
mod pod_roundtrip;
mod protocol_encode_node;
mod protocol_footer;
mod protocol_garbage;
mod protocol_support;
