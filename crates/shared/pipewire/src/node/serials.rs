//! Serial bits of the port's param infos. The daemon treats a flipped
//! serial as changed content (`update_info` in
//! `src/pipewire/impl-port.c`), and a changed EnumFormat renegotiates
//! every link (`port_param_changed` in `src/pipewire/impl-link.c`). So a
//! serial flips only when that param's pods changed, as `pw_stream` does
//! (`emit_port_info` in `src/pipewire/stream.c`).

use crate::Result;
use crate::pod::Pod;
use crate::pod::ids::{param, param_info};

/// Port params in param-info order.
pub(super) const PORT_PARAM_IDS: [u32; 5] = [
    param::ENUM_FORMAT,
    param::META,
    param::IO,
    param::FORMAT,
    param::BUFFERS,
];

/// Last announced content and serial bit per port param.
#[derive(Debug, Default)]
pub(super) struct ParamSerials {
    /// Bodies of the param's pods, concatenated in announcement order;
    /// `None` forces a flip on the next update.
    contents: [Option<Vec<u8>>; PORT_PARAM_IDS.len()],
    serials: [bool; PORT_PARAM_IDS.len()],
}

impl ParamSerials {
    /// Records `pods` as announced. Returns the serial flag per
    /// [`PORT_PARAM_IDS`] entry, flipped for params whose pods changed.
    pub fn update(&mut self, pods: &[Pod<'_>]) -> Result<[u32; PORT_PARAM_IDS.len()]> {
        let mut flags = [0; PORT_PARAM_IDS.len()];
        let slots = self.contents.iter_mut().zip(&mut self.serials);

        for ((param_id, (last_content, serial)), flag) in
            PORT_PARAM_IDS.iter().zip(slots).zip(&mut flags)
        {
            let mut content = Vec::new();

            for pod in pods {
                if pod.as_object()?.id() == *param_id {
                    content.extend_from_slice(pod.body());
                }
            }

            if last_content.as_ref() != Some(&content) {
                *serial = !*serial;
                *last_content = Some(content);
            }

            if *serial {
                *flag = param_info::SERIAL;
            }
        }

        Ok(flags)
    }

    /// Flips `param_id` on the next update even if its pods are equal:
    /// the daemon must re-read it.
    pub fn invalidate(&mut self, param_id: u32) {
        let slots = PORT_PARAM_IDS.iter().zip(&mut self.contents);

        for (id, last_content) in slots {
            if *id == param_id {
                *last_content = None;
            }
        }
    }
}
