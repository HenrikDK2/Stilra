//! Erase old input buffers when extending or draining a connection.
use stilra_sys::secret::erase;

pub(crate) fn append(input: &mut Vec<u8>, bytes: &[u8]) {
    if input.capacity() - input.len() < bytes.len() {
        let mut next = Vec::with_capacity((input.len() + bytes.len()).max(input.capacity() * 2));
        next.extend_from_slice(input);
        erase(input);
        *input = next;
    }
    input.extend_from_slice(bytes);
}

pub(crate) fn discard(input: &mut Vec<u8>, count: usize) {
    let end = input.len() - count;
    input.copy_within(count.., 0);
    erase(&mut input[end..]);
    input.truncate(end);
}
