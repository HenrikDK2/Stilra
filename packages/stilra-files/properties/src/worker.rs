use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

use files_ops::{lanes::PropertyReply, properties::Edited};
use stilra_app::ui::TextEdit;

use super::{Dialog, filename};

pub struct RefreshRequest {
    pub token: u64,
    pub paths: Vec<PathBuf>,
    pub stop: Arc<AtomicBool>,
}

pub struct ReplyOutcome {
    pub start_scan: Option<(u64, Vec<PathBuf>, Arc<AtomicBool>)>,
    pub refresh: bool,
    pub trace: Option<String>,
}

impl Dialog {
    pub fn prepare_refresh(&mut self, token: u64) -> Option<RefreshRequest> {
        if self.state.work.scanning || self.state.work.editing {
            self.state.work.refresh_pending = true;
            return None;
        }

        self.state.token = token;
        self.state.stop = Arc::default();
        Some(RefreshRequest {
            token,
            paths: self.state.paths.clone(),
            stop: self.state.stop.clone(),
        })
    }

    pub fn finish_refresh_submit(&mut self, accepted: bool) {
        self.state.work.scanning = accepted;
        if !accepted {
            self.state.error = Some("Properties worker is busy".into());
        }

        self.invalidate();
    }

    pub fn finish_scan_submit(&mut self, accepted: bool) {
        self.state.work.scanning = accepted;
        if !accepted {
            self.state.error = Some("Properties worker is busy".into());
        }

        self.invalidate();
    }

    pub fn apply_reply(&mut self, token: u64, reply: PropertyReply) -> Option<ReplyOutcome> {
        if self.state.token != token {
            return None;
        }

        let state = &mut self.state;
        let mut refresh = false;
        let mut start_scan = None;
        let mut trace = None;

        match reply {
            PropertyReply::Read(Ok(data)) => {
                state.data = Some(data);
                state.normalize_tab();
                start_scan = Some((token, state.paths.clone(), state.stop.clone()));
            }
            PropertyReply::Read(Err(error)) => {
                state.work.scanning = false;
                state.error = Some(format!("Could not read properties: {error}"));
            }
            PropertyReply::Progress(usage) => state.usage = usage,
            PropertyReply::Scanned(usage, lease) => {
                state.work.scanning = false;
                state.usage = usage;
                state.lease = lease;
                trace = Some(format!(
                    "files-properties bytes={} files={} folders={} stopped={}",
                    usage.bytes, usage.files, usage.folders, usage.stopped
                ));
                refresh = std::mem::take(&mut state.work.refresh_pending) && !usage.stopped;
            }
            PropertyReply::Edited(result) => {
                state.work.editing = false;
                let checksum = state.checksum_pending.take();

                match result {
                    Ok(Edited::Renamed(path)) => {
                        state.name = TextEdit::new(filename(&path), 0);
                        state.editing_name = false;
                        state.paths = vec![path];
                        self.role.toplevel().set_title(state.title());
                        trace = Some("files-properties-renamed".into());
                        refresh = true;
                    }
                    Ok(Edited::Default) => {
                        trace = Some("files-default-saved".into());
                        refresh = true;
                    }
                    Ok(Edited::Permissions) => {
                        state.changed_mask = 0;
                        trace = Some("files-properties-permissions-saved".into());
                        refresh = true;
                    }
                    Ok(Edited::Ownership) => {
                        trace = Some("files-properties-ownership-saved".into());
                        refresh = true;
                    }
                    Ok(Edited::Checksum(value)) => {
                        if let Some(index) = checksum {
                            state.checksums[index] = Some(value);
                            trace = Some("files-properties-checksum-saved".into());
                        }
                    }
                    Err(error) => {
                        if !state.editing_name {
                            state.name = TextEdit::new(filename(&state.paths[0]), 0);
                        }

                        state.error = Some(error.to_string());
                    }
                }

                refresh |= std::mem::take(&mut state.work.refresh_pending);
            }
        }

        self.invalidate();
        Some(ReplyOutcome {
            start_scan,
            refresh,
            trace,
        })
    }
}
