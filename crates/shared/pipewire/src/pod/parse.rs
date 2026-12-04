//! Wire reading and eager validation of untrusted POD bytes.
//!
//! Layout per `spa/include/spa/pod/pod.h`: 8-byte header `{u32 size,
//! u32 type}`, `size` body bytes, padding to 8 that `size` excludes.
//! Containers count their children's padding in their own size; the last
//! child may omit its padding, as libspa's `SPA_POD_FOREACH` allows.
//! Padding contents are ignored, as in libspa.

use super::value::{ChoiceKind, Type};
use super::view::Pod;
use super::{MAX_DEPTH, MAX_POD_SIZE};
use crate::{Error, Result};

/// `sizeof(struct spa_pod)`.
pub(crate) const HEADER_SIZE: usize = 8;

/// `sizeof(struct spa_pod_object_body)` and of a prop's `{key, flags}`.
pub(crate) const OBJECT_BODY_SIZE: usize = 8;

/// `sizeof(struct spa_pod_array_body)`: the child header.
pub(crate) const ARRAY_BODY_SIZE: usize = 8;

/// `sizeof(struct spa_pod_choice_body)`: type, flags, child header.
pub(crate) const CHOICE_BODY_SIZE: usize = 16;

/// Reads `N` bytes at `offset`, or `None` when out of bounds.
pub(crate) fn read_array<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    let end = offset.checked_add(N)?;
    let field = bytes.get(offset..end)?;

    field.try_into().ok()
}

/// Reads a little-endian `u32` at `offset`.
pub(crate) fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    read_array(bytes, offset).map(u32::from_le_bytes)
}

/// Bytes after a pod or prop of `used` bytes plus its padding; empty when
/// the padding runs past the end.
pub(crate) fn skip_padded(bytes: &[u8], used: usize) -> &[u8] {
    let padded = used.next_multiple_of(8);

    bytes.get(padded..).unwrap_or_default()
}

/// Splits the first pod off `bytes` without validating its body.
///
/// Returns the pod and its size without padding.
pub(crate) fn split_pod(bytes: &[u8]) -> Result<(Pod<'_>, usize)> {
    let size = read_u32(bytes, 0).ok_or(Error::Truncated)? as usize;
    let raw_type = read_u32(bytes, 4).ok_or(Error::Truncated)?;

    if size > MAX_POD_SIZE {
        return Err(Error::TooLarge);
    }

    let used = HEADER_SIZE + size;
    let body = bytes.get(HEADER_SIZE..used).ok_or(Error::Truncated)?;
    let pod_type = Type::from_raw(raw_type).ok_or(Error::Malformed("unsupported pod type"))?;

    Ok((Pod::new(pod_type, body), used))
}

/// Validates `pod` and everything nested in it.
///
/// `depth` is the number of containers enclosing `pod`.
pub(crate) fn validate(pod: Pod<'_>, depth: usize) -> Result<()> {
    let pod_type = pod.pod_type();
    let body = pod.body();

    if let Some(size) = pod_type.fixed_size() {
        if body.len() != size {
            return Err(Error::Malformed("pod size does not match type"));
        }

        return Ok(());
    }

    if pod_type != Type::String && pod_type != Type::Bytes && depth >= MAX_DEPTH {
        return Err(Error::TooDeep);
    }

    match pod_type {
        Type::String => validate_string(body),
        Type::Struct => validate_children(body, depth + 1),
        Type::Object => validate_object(body, depth + 1),
        Type::Array => validate_array(body),
        Type::Choice => validate_choice(body),
        _ => Ok(()),
    }
}

fn validate_string(body: &[u8]) -> Result<()> {
    match body.last() {
        Some(0) => Ok(()),
        _ => Err(Error::Malformed("string not NUL-terminated")),
    }
}

fn validate_children(body: &[u8], depth: usize) -> Result<()> {
    let mut rest = body;

    while !rest.is_empty() {
        let (child, used) = split_pod(rest)?;
        validate(child, depth)?;
        rest = skip_padded(rest, used);
    }

    Ok(())
}

fn validate_object(body: &[u8], depth: usize) -> Result<()> {
    let mut rest = body.get(OBJECT_BODY_SIZE..).ok_or(Error::Truncated)?;

    while !rest.is_empty() {
        let value_bytes = rest.get(OBJECT_BODY_SIZE..).ok_or(Error::Truncated)?;
        let (value, used) = split_pod(value_bytes)?;
        validate(value, depth)?;
        rest = skip_padded(rest, OBJECT_BODY_SIZE + used);
    }

    Ok(())
}

fn validate_array(body: &[u8]) -> Result<()> {
    let child_size = read_u32(body, 0).ok_or(Error::Truncated)?;
    let child_type = read_u32(body, 4).ok_or(Error::Truncated)?;
    let elements = body.get(ARRAY_BODY_SIZE..).ok_or(Error::Truncated)?;

    validate_elements(child_size, child_type, elements)
}

fn validate_choice(body: &[u8]) -> Result<()> {
    let kind = read_u32(body, 0).ok_or(Error::Truncated)?;
    let child_size = read_u32(body, 8).ok_or(Error::Truncated)?;
    let child_type = read_u32(body, 12).ok_or(Error::Truncated)?;
    let values = body.get(CHOICE_BODY_SIZE..).ok_or(Error::Truncated)?;

    ChoiceKind::from_raw(kind).ok_or(Error::Malformed("unknown choice type"))?;

    validate_elements(child_size, child_type, values)
}

/// Checks packed Array/Choice elements: a fixed-size element type, the
/// declared child size equal to that type's size, and whole elements only.
fn validate_elements(child_size: u32, child_type: u32, elements: &[u8]) -> Result<()> {
    let element_type =
        Type::from_raw(child_type).ok_or(Error::Malformed("unsupported element type"))?;
    let size = element_type
        .fixed_size()
        .ok_or(Error::Malformed("element type has no fixed size"))?;

    if child_size as usize != size {
        return Err(Error::Malformed("element size does not match type"));
    }

    if size == 0 {
        if !elements.is_empty() {
            return Err(Error::Malformed("elements of zero size"));
        }

        return Ok(());
    }

    if !elements.len().is_multiple_of(size) {
        return Err(Error::Malformed("partial element"));
    }

    Ok(())
}
