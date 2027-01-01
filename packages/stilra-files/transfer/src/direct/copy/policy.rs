//! Keep native durability strict while tolerating unsupported FUSE metadata.

use std::{
    fs::{File, FileTimes, Metadata},
    io,
    os::unix::fs::MetadataExt,
};
use stilra_os_files::file_tree::CopyOptions;

pub(in super::super) struct Policy {
    options: CopyOptions,
    native: bool,
    /// Flush folders as well as files, so that the names of the copied files last too.
    folders: bool,
}

impl Policy {
    pub fn direct() -> Self {
        Self {
            options: CopyOptions::default().removable().sequential(),
            native: false,
            folders: false,
        }
    }

    /// Like [`Self::direct`], for a copy whose source is deleted next.
    pub fn direct_move() -> Self {
        Self {
            folders: true,
            ..Self::direct()
        }
    }

    pub fn native(options: CopyOptions) -> Self {
        Self {
            options,
            native: true,
            folders: true,
        }
    }

    pub fn options(&self) -> &CopyOptions {
        &self.options
    }

    #[cfg(test)]
    pub fn syncs(&self) -> bool {
        self.options.sync()
    }

    pub fn finish(
        &self,
        input: &File,
        output: &File,
        metadata: &Metadata,
        directory: bool,
    ) -> io::Result<()> {
        if let (Ok(accessed), Ok(modified)) = (metadata.accessed(), metadata.modified()) {
            let times = FileTimes::new()
                .set_accessed(accessed)
                .set_modified(modified);
            self.metadata_result(output.set_times(times))?;
        }

        self.metadata_result(stilra_os_files::file_tree::copy_access(
            input,
            output,
            metadata.mode() & 0o777,
        ))?;
        self.synchronize(directory, || output.sync_all())
    }

    fn metadata_result(&self, result: io::Result<()>) -> io::Result<()> {
        if self.native {
            result
        } else {
            ignore_unsupported(result)
        }
    }

    fn synchronize(
        &self,
        directory: bool,
        sync: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if self.options.sync() && (self.folders || !directory) {
            self.metadata_result(sync())?;
        }
        Ok(())
    }
}

pub(in super::super) fn ignore_unsupported(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if super::super::is_unsupported(&error) => Ok(()),
        result => result,
    }
}

#[test]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
fn native_removable_syncs_files_and_directories_and_propagates_errors() {
    let policy = Policy::native(CopyOptions::default().removable());
    for directory in [false, true] {
        let error = policy
            .synchronize(directory, || Err(io::ErrorKind::Unsupported.into()))
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    }
    assert!(
        policy
            .metadata_result(Err(io::ErrorKind::Unsupported.into()))
            .is_err()
    );
    assert!(
        Policy::direct()
            .synchronize(false, || Err(io::ErrorKind::Unsupported.into()))
            .is_ok()
    );
    assert!(
        Policy::direct()
            .synchronize(true, || panic!("direct directories do not require sync"))
            .is_ok()
    );
    let moving = Policy::direct_move();
    for (error, accepted) in [
        (io::ErrorKind::Unsupported, true),
        (io::ErrorKind::StorageFull, false),
    ] {
        assert_eq!(
            moving.synchronize(true, || Err(error.into())).is_ok(),
            accepted,
            "a moved folder must reach the disk before its source is deleted"
        );
    }
    assert!(
        Policy::native(CopyOptions::default())
            .synchronize(false, || panic!(
                "native nonremovable copy does not require sync"
            ))
            .is_ok()
    );
}
