//! The caller half of gcr's `sx-aes-1` exchange, as gnome-keyring speaks it to the prompter
//! (Python `Exchange` in `keyring_prompt.py`): Diffie-Hellman over the 1536-bit RFC 3526
//! group 5 with generator 2, HKDF-SHA256 without salt or info to a 16-byte key, AES-128-CBC
//! with PKCS#7. Written independently of `stilra-polkit`'s prompter half, so a shared mistake
//! cannot hide. Test fake only, never in product.

use aes::Aes128;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use crypto_bigint::{
    BoxedUint, Odd,
    modular::{BoxedMontyForm, BoxedMontyParams},
};

use hkdf::Hkdf;
use sha2::Sha256;
use std::io::{self, Read};

const SERVICE_PRIME: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE65381FFFFFFFFFFFFFFFF",
);
const BYTES: usize = 192;
const PRIME_HEX: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF05",
    "98DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB",
    "9ED529077096966D670C354E4ABC9804F1746C08CA237327FFFFFFFFFFFFFFFF",
);

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.to_string())
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::new();

    for chunk in bytes.chunks(3) {
        let value =
            chunk.iter().fold(0u32, |all, byte| all << 8 | *byte as u32) << (8 * (3 - chunk.len()));

        for position in 0..4 {
            if position <= chunk.len() {
                out.push(ALPHABET[(value >> (18 - 6 * position) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }

    out
}

pub fn decode(text: &str) -> Option<Vec<u8>> {
    let digits = text.trim().trim_end_matches('=');
    let mut out = Vec::new();
    let (mut bits, mut count) = (0u32, 0);

    for digit in digits.bytes() {
        let value = ALPHABET.iter().position(|candidate| *candidate == digit)? as u32;
        bits = bits << 6 | value;
        count += 6;

        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }

    Some(out)
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(bytes.len());

    &bytes[start..]
}

/// One side of the exchange. `receive` yields the plaintext secret of the peer's message.
pub struct Exchange {
    width: usize,
    private: BoxedUint,
    params: BoxedMontyParams,
    public: Vec<u8>,
    key: Option<[u8; 16]>,
}

impl Exchange {
    /// A fresh random private exponent below the prime.
    pub fn new() -> io::Result<Self> {
        let mut private = [0u8; BYTES];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut private)?;

        Self::with_private(private)
    }

    /// A fixed private exponent, for known-answer tests. The top bit is cleared.
    pub fn with_private(private: [u8; BYTES]) -> io::Result<Self> {
        Self::group(private, PRIME_HEX)
    }

    pub fn session() -> io::Result<Self> {
        let mut private = [0; 128];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut private)?;
        Self::group(private, SERVICE_PRIME)
    }

    fn group<const N: usize>(mut private: [u8; N], hex: &str) -> io::Result<Self> {
        let bits = (N * 8) as u32;
        private[0] &= 0x7f;
        let mut prime = [0u8; N];

        for (at, pair) in hex.as_bytes().chunks(2).enumerate() {
            prime[at] = u8::from_str_radix(std::str::from_utf8(pair).unwrap_or("0"), 16)
                .map_err(|_| invalid("prime"))?;
        }

        let modulus = Option::from(Odd::new(
            BoxedUint::from_be_slice(&prime, bits).map_err(|_| invalid("prime"))?,
        ))
        .ok_or_else(|| invalid("prime"))?;
        let params = BoxedMontyParams::new(modulus);
        let private = BoxedUint::from_be_slice(&private, bits).map_err(|_| invalid("private"))?;
        let public = Self::power::<N>(&params, 2, &private)?;

        Ok(Self {
            width: N,
            private,
            public: trim(&public).to_vec(),
            params,
            key: None,
        })
    }

    fn power<const N: usize>(
        params: &BoxedMontyParams,
        base: u64,
        exponent: &BoxedUint,
    ) -> io::Result<Vec<u8>> {
        let mut bytes = [0u8; N];
        bytes[N - 8..].copy_from_slice(&base.to_be_bytes());

        Ok(BoxedMontyForm::new(
            BoxedUint::from_be_slice(&bytes, (N * 8) as u32).map_err(|_| invalid("base"))?,
            params,
        )
        .pow(exponent)
        .retrieve()
        .to_be_bytes()
        .to_vec())
    }

    /// The first message: our public value.
    pub fn public(&self) -> String {
        format!("[sx-aes-1]\npublic={}\n", encode(&self.public))
    }

    /// Takes the peer's message. The first one carries its `public`, which fixes the key; a
    /// message with `secret` and `iv` is decrypted. A message that is not `sx-aes-1` fails.
    pub fn receive(&mut self, text: &str) -> io::Result<Option<Vec<u8>>> {
        let mut lines = text.lines();

        if lines.next().map(str::trim) != Some("[sx-aes-1]") {
            return Err(invalid("not an sx-aes-1 message"));
        }

        let field = |name: &str| {
            text.lines()
                .skip(1)
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        };

        if self.key.is_none() {
            let peer = decode(field("public").ok_or_else(|| invalid("no public"))?)
                .ok_or_else(|| invalid("public"))?;
            self.derive(&peer)?;
        }

        let Some(secret) = field("secret") else {
            return Ok(None);
        };

        let iv: [u8; 16] = decode(field("iv").ok_or_else(|| invalid("no iv"))?)
            .and_then(|iv| iv.try_into().ok())
            .ok_or_else(|| invalid("iv"))?;
        let sealed = decode(secret).ok_or_else(|| invalid("secret"))?;
        Ok(Some(self.open(iv, &sealed)?))
    }

    pub fn open(&self, iv: [u8; 16], sealed: &[u8]) -> io::Result<Vec<u8>> {
        let key = self.key.ok_or_else(|| invalid("no key"))?;
        let plain = cbc::Decryptor::<Aes128>::new(&key.into(), &iv.into())
            .decrypt_padded_vec_mut::<Pkcs7>(sealed)
            .map_err(|_| invalid("padding"))?;

        Ok(plain)
    }

    /// A message carrying `secret` encrypted to the peer, for tests that play the prompter.
    pub fn seal(&self, secret: &[u8], iv: [u8; 16]) -> io::Result<String> {
        let sealed = self.seal_bytes(secret, iv)?;

        Ok(format!(
            "{}secret={}\niv={}\n",
            self.public(),
            encode(&sealed),
            encode(&iv)
        ))
    }

    pub fn seal_bytes(&self, secret: &[u8], iv: [u8; 16]) -> io::Result<Vec<u8>> {
        let key = self.key.ok_or_else(|| invalid("no key"))?;
        Ok(cbc::Encryptor::<Aes128>::new(&key.into(), &iv.into())
            .encrypt_padded_vec_mut::<Pkcs7>(secret))
    }

    pub fn public_key(&self) -> &[u8] {
        &self.public
    }

    pub fn derive(&mut self, peer: &[u8]) -> io::Result<()> {
        let peer = trim(peer);

        if peer.is_empty() || peer.len() > self.width {
            return Err(invalid("public size"));
        }

        let mut bytes = vec![0u8; self.width];
        bytes[self.width - peer.len()..].copy_from_slice(peer);
        let shared = BoxedMontyForm::new(
            BoxedUint::from_be_slice(&bytes, (8 * self.width) as u32)
                .map_err(|_| invalid("public"))?,
            &self.params,
        )
        .pow(&self.private)
        .retrieve()
        .to_be_bytes();
        let mut key = [0u8; 16];
        Hkdf::<Sha256>::new(None, &shared)
            .expand(&[], &mut key)
            .map_err(|_| invalid("kdf"))?;
        self.key = Some(key);

        Ok(())
    }
}
