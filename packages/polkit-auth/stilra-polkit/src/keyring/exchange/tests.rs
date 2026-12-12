use super::{BYTES, Exchange, PRIME, base64};

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn message(public: &[u8]) -> String {
    format!("[sx-aes-1]\npublic={}\n", base64::encode(public))
}

// Independent derivation with Python `cryptography` (DH group 5, HKDF-SHA256, AES-128-CBC).
const PEER: &str = concat!(
    "1242a8a7130a55b48b5961116076b4ecb130cf06fd05301a8384b5540f13b219",
    "b1ec1a560e27d5db43512923ebc121f9fab1fb181729197f95f0d51a890e4c72",
    "9ab31d0205518986ab1bcc8f6c5537b2f2c2bf00080b0e09377cc8b4770afdf2",
    "71a59a709732869fb09586f289f69f976b54f7d2958533d361742ed9e827d05b",
    "f2fdca3a753a19587f7c9223de5196d93d500f38a13d5d9c4893ea91a7bc3958",
    "9dc8c16ed2b813496f88db56673148063bb5d6805aed0aa20d23c30080a4143a",
);

#[test]
fn matches_independent_implementation() {
    let private: [u8; BYTES] = std::array::from_fn(|index| (index + 1) as u8);
    let mut exchange = Exchange::group(&PRIME, &private).unwrap();

    exchange.receive(&message(&hex(PEER))).unwrap();

    assert_eq!(
        **exchange.key.as_ref().unwrap(),
        *hex("46580a84ba7a0c3d020bccb1e4a3c615")
    );

    let iv: [u8; 16] = std::array::from_fn(|index| index as u8);
    let sealed = {
        use cbc::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
        cbc::Encryptor::<aes::Aes128>::new(&(**exchange.key.as_ref().unwrap()).into(), &iv.into())
            .encrypt_padded_vec_mut::<Pkcs7>(b"hunter2")
    };

    assert_eq!(sealed, hex("ba8d5e814500ac680afcbf5aee7b37dc"));
}

#[test]
fn password_round_trips_between_two_sides() {
    let mut prompter = Exchange::new().unwrap();
    let mut client = Exchange::new().unwrap();

    client.receive(&prompter.begin()).unwrap();
    prompter.receive(&client.begin()).unwrap();

    let sent = prompter.send(Some(b"correct horse")).unwrap();
    let received = client.receive(&sent).unwrap().unwrap();

    assert_eq!(&**received, b"correct horse");
    assert!(
        client
            .receive(&prompter.send(None).unwrap())
            .unwrap()
            .is_none()
    );
}

#[test]
fn rejects_public_keys_that_force_the_secret() {
    let mut one = vec![0; BYTES];
    one[BYTES - 1] = 1;
    let mut below = PRIME;
    below[BYTES - 1] -= 1;
    let oversized = vec![1; BYTES + 1];

    for hostile in [
        &[][..],
        &[0],
        &[1],
        &one,
        &below,
        &PRIME,
        &[0xff; BYTES],
        &oversized,
    ] {
        let mut exchange = Exchange::new().unwrap();

        assert!(exchange.receive(&message(hostile)).is_err());
        assert!(exchange.key.is_none());
    }
}

#[test]
fn rejects_malformed_messages() {
    let client = Exchange::new().unwrap();
    let good = client.begin();

    for bad in [
        "",
        "public=AAAA\n",
        "[other]\npublic=AAAA\n",
        "[sx-aes-1]\n",
        "[sx-aes-1]\npublic=!!!!\n",
        "[sx-aes-1]\npublic=AA=A\n",
        "[sx-aes-1]\ngarbage\n",
    ] {
        let mut exchange = Exchange::new().unwrap();

        assert!(exchange.receive(bad).is_err(), "{bad:?}");
    }

    let mut exchange = Exchange::new().unwrap();
    exchange.receive(&good).unwrap();

    for tail in [
        "secret=AAAAAAAAAAAAAAAAAAAAAA==\niv=AAAA\n",
        "secret=AAAA\niv=AAAAAAAAAAAAAAAAAAAAAA==\n",
        "secret=AAAAAAAAAAAAAAAAAAAAAA==\niv=AAAAAAAAAAAAAAAAAAAAAA==\n",
        "secret=AAAAAAAAAAAAAAAAAAAAAA==\n",
    ] {
        assert!(
            exchange.receive(&format!("{good}{tail}")).is_err(),
            "{tail:?}"
        );
    }
}

#[test]
fn base64_round_trips_and_rejects_bad_padding() {
    for length in 0..8 {
        let data: Vec<u8> = (0..length).map(|byte| byte * 37).collect();

        assert_eq!(base64::decode(&base64::encode(&data)).unwrap(), data);
    }

    assert_eq!(base64::encode(b"Man"), "TWFu");
    assert_eq!(base64::encode(b"Ma"), "TWE=");
    assert!(base64::decode("TW=u").is_none());
    assert!(base64::decode("TWE=TWE=").is_none());
    assert!(base64::decode("TWE").is_none());
}

// OpenSSL BN_get_rfc2409_prime_1024, Python pow(2, 5047, p), then
// cryptography HKDF-SHA256 and AES-CBC. Shared value starts with a zero
// byte, which the Secret Service requires retaining before derivation.
#[test]
fn secret_service_vector_and_invalid_peers() {
    use super::{KeyringExchange, SERVICE_PRIME};
    let private: [u8; 128] = std::array::from_fn(|index| (index + 1) as u8);
    let mut exchange = Exchange::group(&SERVICE_PRIME, &private).unwrap();
    let mut below = SERVICE_PRIME;
    below[127] -= 1;
    for peer in [
        &[][..],
        &[0],
        &[1],
        &below,
        &SERVICE_PRIME,
        &[0xff; 128],
        &[0; 129],
    ] {
        assert!(exchange.establish(peer).is_err());
        assert!(exchange.key.is_none());
    }
    let peer = hex(concat!(
        "778800cade016f265a046b0b755b5b9736d611b063a0b2599088f88c71e9bb15",
        "e20302744cfa9c93814c20c74236318810cd15ea63d0360f5e54e011c835364e",
        "dbb56c04968bc3ed671eced0e44ebe2a33bf6d91aa7e0ad421ce5c4dfcc1843e",
        "63b85e5ee97966bc1516f5c447504603e27f3a375aaf48e2f482c962b86a2c85"
    ));
    exchange.establish(&peer).unwrap();
    let iv = std::array::from_fn(|index| index as u8);
    let mut sealed = hex("87c87535e62fa328f4780403283ea9e7");
    let length = exchange.decrypt(iv, &mut sealed).unwrap();
    assert_eq!(&sealed[..length], b"stored-secret");
    let first = exchange.encrypt(b"stored-secret").unwrap();
    let second = exchange.encrypt(b"stored-secret").unwrap();
    assert_ne!(first.0, second.0);
    assert_ne!(first.1, second.1);
}
