//! Client-node method encoding: field order of Update, PortUpdate and
//! PortBuffers, info masking, fd counting, limits.

mod protocol_support;

use stilra_pipewire::Error;
use stilra_pipewire::pod::Fraction;
use stilra_pipewire::protocol::flags::{port_change, port_update};
use stilra_pipewire::protocol::{ClientMessage, Direction, Encoder, ParamInfo, PortInfo};

#[test]
fn too_many_param_infos_fail_and_leave_buffer_untouched() {
    let infos = [ParamInfo { id: 0, flags: 0 }; 129];
    let info = PortInfo {
        change_mask: port_change::PARAMS,
        flags: 0,
        rate: Fraction { num: 0, denom: 1 },
        props: &[],
        params: &infos,
    };

    let mut encoder = Encoder::new();
    let mut out = vec![0xab];

    let result = encoder.encode(
        &mut out,
        &ClientMessage::PortUpdate {
            node: 3,
            direction: Direction::Output,
            port_id: 0,
            change_mask: port_update::INFO,
            params: &[],
            info: Some(&info),
        },
    );

    assert_eq!(result, Err(Error::TooLarge));
    assert_eq!(out, [0xab]);

    let next = encoder
        .encode(
            &mut out,
            &ClientMessage::SetActive {
                node: 3,
                active: true,
            },
        )
        .unwrap();
    assert_eq!(next.seq, 0);
}
