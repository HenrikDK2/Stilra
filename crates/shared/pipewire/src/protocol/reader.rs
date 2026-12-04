//! Typed field reads shared by the event decoders.

use super::{Direction, ID_INVALID};
use crate::pod::{Dict, Fields, Object};
use crate::{Error, Result};

/// Fields of one message payload plus the number of fds it carries.
pub(crate) struct Reader<'a> {
    fields: Fields<'a>,
    n_fds: u32,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(fields: Fields<'a>, n_fds: u32) -> Self {
        Self { fields, n_fds }
    }

    /// Int field holding an unsigned value (ids, sizes, offsets); the
    /// protocol writes `uint32_t` as Int, so the bits are kept as is.
    pub(crate) fn u32(&mut self) -> Result<u32> {
        Ok(self.fields.next_int()? as u32)
    }

    pub(crate) fn int(&mut self) -> Result<i32> {
        self.fields.next_int()
    }

    pub(crate) fn id(&mut self) -> Result<u32> {
        self.fields.next_id()
    }

    /// Long field holding an unsigned mask.
    pub(crate) fn u64(&mut self) -> Result<u64> {
        Ok(self.fields.next_long()? as u64)
    }

    /// String field; a None pod (NULL string) reads as "".
    pub(crate) fn text(&mut self) -> Result<&'a str> {
        Ok(self.fields.next_opt_string()?.unwrap_or_default())
    }

    /// Dict wrapped in its own Struct (`parse_dict_struct`).
    pub(crate) fn dict_struct(&mut self) -> Result<Dict<'a>> {
        self.fields.next_struct()?.next_dict()
    }

    pub(crate) fn direction(&mut self) -> Result<Direction> {
        Direction::from_raw(self.u32()?).ok_or(Error::Malformed("unknown port direction"))
    }

    /// Object field, or `None` for a None pod (`SPA_POD_PodObject`).
    pub(crate) fn opt_object(&mut self) -> Result<Option<Object<'a>>> {
        let pod = self.fields.next_pod()?;

        if pod.is_none() {
            return Ok(None);
        }

        pod.as_object().map(Some)
    }

    /// Object field that must be present.
    pub(crate) fn object(&mut self) -> Result<Object<'a>> {
        self.opt_object()?
            .ok_or(Error::Malformed("missing object pod"))
    }

    /// Fd field naming an fd of this message.
    pub(crate) fn fd(&mut self) -> Result<usize> {
        self.opt_fd()?.ok_or(Error::Malformed("missing fd"))
    }

    /// Fd field; `None` when the sender passed no fd (`SPA_ID_INVALID`
    /// or -1). Any other index must be below the message's `n_fds`.
    pub(crate) fn opt_fd(&mut self) -> Result<Option<usize>> {
        let raw = self.fields.next_fd()?;

        if raw == -1 || raw == i64::from(ID_INVALID) {
            return Ok(None);
        }

        let index = u32::try_from(raw).map_err(|_| Error::Malformed("fd index out of range"))?;

        if index >= self.n_fds {
            return Err(Error::Malformed("fd index beyond message fds"));
        }

        Ok(Some(index as usize))
    }

    /// Remaining fields, for nested readers.
    pub(crate) fn fields(&mut self) -> &mut Fields<'a> {
        &mut self.fields
    }
}
