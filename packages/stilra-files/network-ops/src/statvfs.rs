use std::{io, path::Path};

use stilra_sys::fs::{Space, statvfs};

pub fn read(path: &Path) -> io::Result<Space> {
    statvfs(path)
}
