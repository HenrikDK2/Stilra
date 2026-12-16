//! Shared gcr prompter and Secret Service exchange. Secret Service uses
//! RFC 2409 group 2 (1024 bits) and binary fields. The gcr format follows.
//!
//! Diffie-Hellman over the 1536-bit IKE group (RFC 3526 group 5, generator 2),
//! HKDF-SHA256 (no salt, no info) to a 16 byte key, AES-128-CBC with PKCS#7 and a
//! random IV. The text format is a GKeyFile section `[sx-aes-1]` with base64
//! `public`, `secret` and `iv` keys. The exchange only resists passive observers,
//! which is what the Secret Service prompter protocol asks of it.

use aes::Aes128;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use crypto_bigint::{
    BoxedUint, Odd,
    modular::{BoxedMontyForm, BoxedMontyParams},
};

use hkdf::Hkdf;
use sha2::Sha256;
use std::{fs::File, io, io::Read};
use zeroize::{Zeroize, Zeroizing};

use stilra_os::base64;

use stilra_network::secret_agent::Exchange as KeyringExchange;
const BYTES: usize = 192;
const SECTION: &str = "[sx-aes-1]";
const SERVICE_PRIME: [u8; 128] = prime(concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE65381FFFFFFFFFFFFFFFF",
));
const PRIME: [u8; BYTES] = prime(concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74",
    "020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F1437",
    "4FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF05",
    "98DA48361C55D39A69163FA8FD24CF5F83655D23DCA3AD961C62F356208552BB",
    "9ED529077096966D670C354E4ABC9804F1746C08CA237327FFFFFFFFFFFFFFFF",
));

const fn prime<const N: usize>(text: &str) -> [u8; N] {
    let hex = text.as_bytes();
    let mut out = [0; N];
    let mut index = 0;

    while index < N {
        out[index] = nibble(hex[index * 2]) << 4 | nibble(hex[index * 2 + 1]);
        index += 1;
    }

    out
}

const fn nibble(digit: u8) -> u8 {
    match digit {
        b'0'..=b'9' => digit - b'0',
        _ => digit - b'A' + 10,
    }
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn random(bytes: &mut [u8]) -> io::Result<()> {
    File::open("/dev/urandom")?.read_exact(bytes)
}

pub(crate) fn network_exchange() -> io::Result<Box<dyn KeyringExchange>> {
    Ok(Box::new(Exchange::random_group(&SERVICE_PRIME)?))
}

pub struct Exchange {
    modulus: &'static [u8],
    private: BoxedUint,
    public: Vec<u8>,
    params: BoxedMontyParams,
    key: Option<Zeroizing<[u8; 16]>>,
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.private.zeroize();
    }
}

impl Exchange {
    pub fn new() -> io::Result<Self> {
        Self::random_group(&PRIME)
    }

    fn random_group(modulus: &'static [u8]) -> io::Result<Self> {
        let mut private = Zeroizing::new(vec![0u8; modulus.len()]);

        loop {
            random(&mut private)?;
            // Below the prime for certain, and never zero.
            private[0] &= 0x7f;

            if private.iter().any(|byte| *byte != 0) {
                return Self::group(modulus, &private);
            }
        }
    }

    fn group(modulus: &'static [u8], private: &[u8]) -> io::Result<Self> {
        let bits = (modulus.len() * 8) as u32;
        let prime = Option::from(Odd::new(
            BoxedUint::from_be_slice(modulus, bits).map_err(|_| invalid("prime"))?,
        ))
        .ok_or_else(|| invalid("prime"))?;
        let params = BoxedMontyParams::new(prime);
        let mut generator = vec![0u8; modulus.len()];
        generator[modulus.len() - 1] = 2;
        let private = BoxedUint::from_be_slice(private, bits).map_err(|_| invalid("private"))?;
        let public = BoxedMontyForm::new(
            BoxedUint::from_be_slice(&generator, bits).map_err(|_| invalid("generator"))?,
            &params,
        )
        .pow(&private)
        .retrieve();

        Ok(Self {
            modulus,
            private,
            public: trim(&public.to_be_bytes()).to_vec(),
            params,
            key: None,
        })
    }

    /// First message, sent before the peer's public key is known.
    pub fn begin(&self) -> String {
        format!("{SECTION}\npublic={}\n", base64::encode(&self.public))
    }

    /// Message carrying `secret` (when present) encrypted to the peer.
    pub fn send(&self, secret: Option<&[u8]>) -> io::Result<String> {
        let mut text = self.begin();

        if let Some(secret) = secret {
            let (iv, sealed) = self.encrypt(secret)?;
            // perf-ok: keyring crypto, once per exchange; left as reviewed.
            #[expect(
                clippy::format_push_string,
                reason = "perf-ok: keyring crypto, once per exchange"
            )]
            text.push_str(&format!(
                "secret={}\niv={}\n",
                base64::encode(&sealed),
                base64::encode(&iv)
            ));
        }

        Ok(text)
    }

    /// Accept the peer's message: derive the key from its first `public`, and
    /// return the decrypted secret when one is attached.
    pub fn receive(&mut self, text: &str) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut lines = text.lines();

        if lines.next().map(str::trim) != Some(SECTION) {
            return Err(invalid("section"));
        }

        let (mut public, mut secret, mut iv) = (None, None, None);

        for line in lines {
            match line.split_once('=') {
                Some(("public", value)) => public = Some(value),
                Some(("secret", value)) => secret = Some(value),
                Some(("iv", value)) => iv = Some(value),
                _ if line.trim().is_empty() => {}
                _ => return Err(invalid("line")),
            }
        }

        if self.key.is_none() {
            let peer = base64::decode(public.ok_or_else(|| invalid("public"))?)
                .ok_or_else(|| invalid("public"))?;
            self.derive(&peer)?;
        }

        let Some(secret) = secret else {
            return Ok(None);
        };

        let iv: [u8; 16] = base64::decode(iv.ok_or_else(|| invalid("iv"))?)
            .and_then(|iv| iv.try_into().ok())
            .ok_or_else(|| invalid("iv"))?;
        let sealed = base64::decode(secret).ok_or_else(|| invalid("secret"))?;
        let mut plain = Zeroizing::new(sealed);
        let len = self.decrypt(iv, &mut plain)?;
        plain.truncate(len);
        Ok(Some(plain))
    }

    fn derive(&mut self, peer: &[u8]) -> io::Result<()> {
        let size = self.modulus.len();
        let mut padded = vec![0u8; size];

        if peer.is_empty() || peer.len() > size {
            return Err(invalid("public size"));
        }

        padded[size - peer.len()..].copy_from_slice(peer);

        // Reject 0, 1, p - 1 and anything not below p: they force a known secret.
        let mut upper = self.modulus.to_vec();
        upper[size - 1] -= 1;
        let mut one = vec![0u8; size];
        one[size - 1] = 1;

        if padded.as_slice() <= one.as_slice() || padded.as_slice() >= upper.as_slice() {
            return Err(invalid("public range"));
        }

        let mut shared = BoxedMontyForm::new(
            BoxedUint::from_be_slice(&padded, (size * 8) as u32).map_err(|_| invalid("public"))?,
            &self.params,
        )
        .pow(&self.private)
        .retrieve();
        let mut bytes = Zeroizing::new(shared.to_be_bytes());
        shared.zeroize();
        let mut key = Zeroizing::new([0u8; 16]);

        Hkdf::<Sha256>::new(None, &bytes)
            .expand(&[], &mut *key)
            .map_err(|_| invalid("kdf"))?;
        bytes.zeroize();
        self.key = Some(key);

        Ok(())
    }
}

impl KeyringExchange for Exchange {
    fn public_key(&self) -> &[u8] {
        &self.public
    }

    fn establish(&mut self, peer: &[u8]) -> io::Result<()> {
        self.derive(peer)
    }

    fn encrypt(&self, plain: &[u8]) -> io::Result<([u8; 16], Vec<u8>)> {
        let key = self.key.as_ref().ok_or_else(|| invalid("no peer key"))?;
        let mut iv = [0u8; 16];
        random(&mut iv)?;
        let sealed = cbc::Encryptor::<Aes128>::new(&(**key).into(), &iv.into())
            .encrypt_padded_vec_mut::<Pkcs7>(plain);
        Ok((iv, sealed))
    }

    fn decrypt(&self, iv: [u8; 16], bytes: &mut [u8]) -> io::Result<usize> {
        let key = self.key.as_ref().ok_or_else(|| invalid("no key"))?;
        cbc::Decryptor::<Aes128>::new(&(**key).into(), &iv.into())
            .decrypt_padded_mut::<Pkcs7>(bytes)
            .map(|text| text.len())
            .map_err(|_| invalid("padding"))
    }
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(bytes.len());

    &bytes[start..]
}

#[cfg(test)]
mod tests;
