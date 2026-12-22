//! RANDR requests: the monitors of the X screen and which one is primary.

use super::*;

const RANDR_SELECT_INPUT: u8 = 4;
const RANDR_GET_OUTPUT_INFO: u8 = 9;
const RANDR_GET_SCREEN_RESOURCES_CURRENT: u8 = 25;
const RANDR_SET_OUTPUT_PRIMARY: u8 = 30;

/// SelectInput mask: ScreenChangeNotify and the output part of RRNotify.
const OUTPUT_CHANGES: u32 = 1 | 1 << 2;

/// Fixed part of a GetOutputInfo reply; CRTCs, modes, clones and the name follow.
const OUTPUT_INFO_LEN: usize = 36;

impl Connection {
    /// Asks for an event on every change of the screen's outputs.
    pub fn randr_select_output_changes(&mut self, extension: Extension, root: u32) -> Sequence {
        let body = [root, OUTPUT_CHANGES];
        self.request(extension.opcode, RANDR_SELECT_INPUT, &body, &[])
    }

    /// The reply feeds [`randr_outputs`].
    pub fn randr_screen_resources(&mut self, extension: Extension, root: u32) -> Sequence {
        let minor = RANDR_GET_SCREEN_RESOURCES_CURRENT;
        self.request(extension.opcode, minor, &[root], &[])
    }

    /// The reply feeds [`randr_output_name`].
    pub fn randr_output_info(&mut self, extension: Extension, output: u32) -> Sequence {
        let body = [output, 0];
        self.request(extension.opcode, RANDR_GET_OUTPUT_INFO, &body, &[])
    }

    pub fn randr_set_primary(&mut self, extension: Extension, root: u32, output: u32) -> Sequence {
        let body = [root, output];
        self.request(extension.opcode, RANDR_SET_OUTPUT_PRIMARY, &body, &[])
    }
}

fn count(reply: &[u8], at: usize) -> Option<usize> {
    let bytes = reply.get(at..at + 2)?;
    Some(usize::from(u16::from_le_bytes(bytes.try_into().ok()?)))
}

/// Output ids of a GetScreenResourcesCurrent reply.
pub fn randr_outputs(reply: &[u8]) -> Vec<u32> {
    let outputs = || {
        let start = 32 + 4 * count(reply, 16)?;
        reply.get(start..start + 4 * count(reply, 18)?)
    };

    outputs()
        .unwrap_or_default()
        .as_chunks()
        .0
        .iter()
        .map(|id| u32::from_le_bytes(*id))
        .collect()
}

/// Name in a GetOutputInfo reply.
pub fn randr_output_name(reply: &[u8]) -> Option<&[u8]> {
    let lists = count(reply, 26)? + count(reply, 28)? + count(reply, 32)?;
    let start = OUTPUT_INFO_LEN + 4 * lists;

    reply.get(start..start + count(reply, 34)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(counts: &[(usize, u16)], tail: &[u8], fixed: usize) -> Vec<u8> {
        let mut bytes = vec![0; fixed];
        for &(at, count) in counts {
            bytes[at..at + 2].copy_from_slice(&count.to_le_bytes());
        }
        bytes.extend(tail);
        bytes
    }

    #[test]
    fn outputs_follow_the_crtcs() {
        let tail = [[7, 0, 0, 0], [1, 0, 0, 0], [2, 1, 0, 0]].concat();
        let bytes = reply(&[(16, 1), (18, 2)], &tail, 32);
        assert_eq!(randr_outputs(&bytes), [1, 258]);
        assert!(randr_outputs(&bytes[..36]).is_empty(), "cut short");
        assert!(randr_outputs(&[]).is_empty());
    }

    #[test]
    fn the_name_follows_crtcs_modes_and_clones() {
        let mut tail = vec![0; 12];
        tail.extend(b"DP-1");
        let bytes = reply(&[(26, 1), (28, 1), (32, 1), (34, 4)], &tail, 36);
        assert_eq!(randr_output_name(&bytes), Some(&b"DP-1"[..]));
        assert_eq!(randr_output_name(&bytes[..50]), None, "cut short");
        assert_eq!(randr_output_name(&[]), None);
    }
}
