use super::Result;
use std::{ffi::OsString, path::PathBuf};
use stilra_config::{default_path, edit_file, set_block_settings};

pub struct Options {
    path: Option<PathBuf>,
    dry: bool,
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut path = None;
        let mut dry = false;

        while let Some(arg) = args.next() {
            if arg == "--dry-run" {
                dry = true;
            } else if arg == "--config" {
                path = Some(args.next().ok_or("--config needs a path")?.into());
            } else {
                return Err("usage: wm-calibrate [--config FILE] [--dry-run]".into());
            }
        }

        Ok(Self { path, dry })
    }

    pub fn finish(self, values: [i32; 3]) -> Result<()> {
        let fields = [
            ("reference-white", values[0].to_string()),
            ("peak", values[1].to_string()),
            ("min", format!("{:.3}", values[2] as f64 / 1000.)),
        ];

        if self.dry {
            print!("{}", set_block_settings("", "output", &fields)?);
            return Ok(());
        }

        let path = self
            .path
            .or_else(default_path)
            .ok_or("no config directory")?;
        edit_file(&path, "output", &fields)?;

        Ok(())
    }
}
