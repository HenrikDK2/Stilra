//! Client message encoding: byte-exact goldens hand-computed from the
//! field order in `protocol-native.c`, and sequence numbering.

mod protocol_support;

use protocol_support::encode_one;
use shared_pipewire::pod::Pod;
use shared_pipewire::protocol::{CLIENT_NODE_FACTORY, ClientMessage, Encoder, Interface};

/// Encoded `(opcode << 24) | size` header word.
fn opcode_word(opcode: u32, size: usize) -> u32 {
    (opcode << 24) | size as u32
}

/// Pod header: body size, then type.
fn pod_header(words: &mut Vec<u32>, size: usize, pod_type: u32) {
    words.push(size as u32);
    words.push(pod_type);
}

/// Int pod: 8-byte header, 4-byte value, 4 bytes padding.
fn int_pod(words: &mut Vec<u32>, value: u32) {
    pod_header(words, 4, 4);
    words.push(value);
    words.push(0);
}

/// String pod: text plus NUL, zero padded to 8 bytes.
fn string_pod(bytes: &mut Vec<u8>, text: &str) {
    let size = text.len() + 1;

    bytes.extend((size as u32).to_le_bytes());
    bytes.extend(8u32.to_le_bytes());
    bytes.extend(text.as_bytes());
    bytes.resize(bytes.len() + size.next_multiple_of(8) - text.len(), 0);
}

fn to_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

#[test]
fn hello_is_byte_exact() {
    let out = encode_one(&ClientMessage::Hello { version: 4 });

    let mut words = vec![0, opcode_word(1, 24), 0, 0];
    pod_header(&mut words, 16, 14);
    int_pod(&mut words, 4);
    assert_eq!(out, to_bytes(&words));
}

#[test]
fn get_registry_is_byte_exact() {
    let out = encode_one(&ClientMessage::GetRegistry {
        version: 3,
        new_id: 2,
    });

    let mut words = vec![0, opcode_word(5, 40), 0, 0];
    pod_header(&mut words, 32, 14);
    int_pod(&mut words, 3);
    int_pod(&mut words, 2);
    assert_eq!(out, to_bytes(&words));
}

#[test]
fn create_object_client_node_is_byte_exact() {
    let props = [("media.class", "Video/Source")];
    let out = encode_one(&ClientMessage::CreateObject {
        factory_name: CLIENT_NODE_FACTORY,
        interface_type: Interface::ClientNode.type_name(),
        version: Interface::ClientNode.version(),
        props: &props,
        new_id: 3,
    });

    // Struct { String factory, String type, Int version,
    //          Struct { Int n_items, String key, String value }, Int new_id }
    let mut dict = Vec::new();
    dict.extend(to_bytes(&{
        let mut words = Vec::new();
        int_pod(&mut words, 1);
        words
    }));
    string_pod(&mut dict, "media.class");
    string_pod(&mut dict, "Video/Source");

    let mut body = Vec::new();
    string_pod(&mut body, "client-node");
    string_pod(&mut body, "PipeWire:Interface:ClientNode");
    body.extend(to_bytes(&{
        let mut words = Vec::new();
        int_pod(&mut words, 6);
        pod_header(&mut words, dict.len(), 14);
        words
    }));
    body.extend(&dict);
    body.extend(to_bytes(&{
        let mut words = Vec::new();
        int_pod(&mut words, 3);
        words
    }));

    let mut expected = to_bytes(&[0, opcode_word(6, body.len() + 8), 0, 0]);
    expected.extend(to_bytes(&[body.len() as u32, 14]));
    expected.extend(&body);
    assert_eq!(body.len(), 24 + 40 + 16 + 8 + 16 + 24 + 24 + 16);
    assert_eq!(out, expected);
}

#[test]
fn sequence_numbers_count_up_and_sync_carries_async_seq() {
    let mut encoder = Encoder::new();
    let mut out = Vec::new();

    let hello = encoder
        .encode(&mut out, &ClientMessage::Hello { version: 4 })
        .unwrap();
    let sync = encoder
        .encode(&mut out, &ClientMessage::Sync { id: 0 })
        .unwrap();

    assert_eq!((hello.seq, sync.seq), (0, 1));
    assert_eq!(sync.done_seq(), (1 << 30) | 1);

    let sync_message = &out[40..];
    let header_seq = u32::from_le_bytes(sync_message[8..12].try_into().unwrap());
    let mut fields = Pod::parse(&sync_message[16..])
        .unwrap()
        .as_struct()
        .unwrap();

    assert_eq!(header_seq, 1);
    assert_eq!(fields.next_int(), Ok(0));
    assert_eq!(fields.next_int(), Ok(sync.done_seq()));
}
