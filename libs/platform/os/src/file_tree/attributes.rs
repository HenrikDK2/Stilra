//! Extended attributes and POSIX ACLs follow a copy when the destination allows.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io,
    os::unix::fs::PermissionsExt,
};

use stilra_sys_net::xattr::{ACL_ACCESS, ACL_DEFAULT, get, list, set};

const GROUP_OBJ: u16 = 4;

/// Group permission bits of a file whose access ACL cannot be copied. With an
/// ACL the group bits of the mode show the mask, which can grant far more than
/// the owning group has, so read the group entry instead.
///
/// `acl` is the raw `system.posix_acl_access` value; `None` for a malformed one.
pub fn acl_group_mode(mode: u32, acl: &[u8]) -> Option<u32> {
    let entries = acl.strip_prefix(&2u32.to_le_bytes())?;

    let (entries, rest) = entries.as_chunks::<8>();

    if !rest.is_empty() {
        return None;
    }

    let group = entries.iter().find_map(|entry| {
        let tag = u16::from_le_bytes([entry[0], entry[1]]);
        let permission = u16::from_le_bytes([entry[2], entry[3]]);

        (tag == GROUP_OBJ).then_some(u32::from(permission & 7))
    })?;

    Some((mode & !0o070) | (group << 3))
}

/// Copy `mode`, user attributes and ACLs from `input` to `output`, which must still be
/// writable. Setting a `user.` attribute needs write permission on the file, so those go
/// before a mode that can take it away; ACLs refine the mode and go after it.
///
/// Only an error from setting the mode is returned: a destination without support for the
/// rest keeps what it can. If the access ACL cannot be copied, the group bits come from the
/// ACL's group entry rather than its mask.
pub fn copy_access(input: &File, output: &File, mode: u32) -> io::Result<()> {
    let names = list(input).unwrap_or_default();
    let copy = |name: &OsStr| -> Option<Vec<u8>> {
        let value = get(input, name).ok()?;
        set(output, name, &value).is_err().then_some(value)
    };

    for name in names.iter().filter(|name| user(name)) {
        copy(name);
    }

    let applied = output.set_permissions(fs::Permissions::from_mode(mode));
    let mut lost_acl = None;

    for name in names
        .iter()
        .filter(|name| *name == ACL_ACCESS || *name == ACL_DEFAULT)
    {
        let lost = copy(name);

        if name == ACL_ACCESS {
            lost_acl = lost;
        }
    }

    if let Some(mode) = lost_acl.and_then(|acl| acl_group_mode(mode, &acl)) {
        let _ = output.set_permissions(fs::Permissions::from_mode(mode));
    }

    applied
}

fn user(name: &OsStr) -> bool {
    name.as_encoded_bytes().starts_with(b"user.")
}
