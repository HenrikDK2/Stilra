//! Extended attributes and POSIX ACLs follow a copy when the destination allows.

use std::{
    ffi::OsStr,
    fs::{self, File},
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

fn portable(name: &OsStr) -> bool {
    name == ACL_ACCESS || name == ACL_DEFAULT || name.as_encoded_bytes().starts_with(b"user.")
}

/// Copy user attributes and ACLs from `input` to `output`, after the mode was
/// applied. Never fails: a destination without support keeps what it can. If
/// the access ACL cannot be copied, the group bits come from the ACL's group
/// entry rather than its mask.
pub fn copy_attributes(input: &File, output: &File, mode: u32) {
    let Ok(names) = list(input) else {
        return;
    };
    let mut lost_acl = None;

    for name in names.iter().filter(|name| portable(name)) {
        let Ok(value) = get(input, name) else {
            continue;
        };
        let copied = set(output, name, &value).is_ok();

        if name == ACL_ACCESS && !copied {
            lost_acl = Some(value);
        }
    }

    if let Some(mode) = lost_acl.and_then(|acl| acl_group_mode(mode & 0o777, &acl)) {
        let _ = output.set_permissions(fs::Permissions::from_mode(mode));
    }
}
