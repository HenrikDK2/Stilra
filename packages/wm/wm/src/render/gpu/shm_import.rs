//! Whether shm commits are copied on the GPU from the client's own pages.
//!
//! A client buffer wrapped by `/dev/udmabuf` becomes a Vulkan transfer source, so a
//! commit records one GPU copy of its damage instead of a CPU copy into staging.
//! Drivers differ in what foreign dma-bufs they take as buffer memory, so each
//! renderer proves the whole path once at creation (`Canvas::probe_shm_source`);
//! any failure turns the path off for the session and names the failed step.
//! `STILRA_SHM_IMPORT=0` turns it off without probing.
use stilra_sys::dmabuf::Udmabuf;
use stilra_sys::vk::{Canvas, ProbeFailure};

/// Kill switch: `0` keeps every shm commit on the CPU copy path.
const SWITCH: &str = "STILRA_SHM_IMPORT";

pub(crate) enum ShmImport {
    /// The device copied a probe pattern from a udmabuf; `Udmabuf` wraps client buffers.
    Udmabuf(
        #[expect(
            dead_code,
            reason = "wraps client buffers once commits are wired (UD step 2)"
        )]
        Udmabuf,
    ),
    /// Commits copy on the CPU, for this reason.
    Copy(String),
}

impl ShmImport {
    /// Probes `canvas`'s device once. Logs the reason when the path stays off.
    pub(super) fn probe(canvas: &Canvas) -> Self {
        let disabled = std::env::var_os(SWITCH).is_some_and(|value| value == "0");
        let import = Self::decide(disabled, Udmabuf::open(), |device| {
            canvas.probe_shm_source(device)
        });

        if let Self::Copy(reason) = &import {
            stilra_log::info!("renderer", "shm import off: {reason}");
        }

        import
    }

    fn decide(
        disabled: bool,
        device: std::io::Result<Udmabuf>,
        probe: impl FnOnce(&Udmabuf) -> Result<(), ProbeFailure>,
    ) -> Self {
        if disabled {
            return Self::Copy(format!("{SWITCH}=0"));
        }

        let device = match device {
            Ok(device) => device,
            Err(error) => return Self::Copy(format!("open /dev/udmabuf: {error}")),
        };

        match probe(&device) {
            Ok(()) => Self::Udmabuf(device),
            Err(failure) => Self::Copy(format!("probe {failure}")),
        }
    }

    /// One line for reports: `udmabuf-buffer` or `copy (<reason>)`.
    pub(crate) fn report(&self) -> String {
        match self {
            Self::Udmabuf(_) => "udmabuf-buffer".into(),
            Self::Copy(reason) => format!("copy ({reason})"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ShmImport;
    use std::io::{Error, ErrorKind};
    use stilra_sys::vk::ProbeFailure;

    fn missing() -> std::io::Result<stilra_sys::dmabuf::Udmabuf> {
        Err(Error::new(ErrorKind::NotFound, "absent"))
    }

    #[test]
    fn the_kill_switch_wins_without_opening_the_device() {
        let import = ShmImport::decide(true, missing(), |_| panic!("probed"));
        assert_eq!(import.report(), "copy (STILRA_SHM_IMPORT=0)");
    }

    #[test]
    fn a_missing_device_node_keeps_the_copy_path() {
        let import = ShmImport::decide(false, missing(), |_| panic!("probed"));
        assert_eq!(import.report(), "copy (open /dev/udmabuf: absent)");
    }

    #[test]
    fn a_failed_probe_names_its_step() {
        let Ok(device) = stilra_sys::dmabuf::Udmabuf::open() else {
            eprintln!("skipped: /dev/udmabuf does not open");
            return;
        };

        let import = ShmImport::decide(false, Ok(device), |_| {
            Err(ProbeFailure {
                step: "compare",
                error: Error::other("texture differs from the pattern"),
            })
        });

        assert_eq!(
            import.report(),
            "copy (probe compare: texture differs from the pattern)"
        );
    }
}
