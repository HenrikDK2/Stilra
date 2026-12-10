//! `sx-aes-1` against values computed by Python's `cryptography` (the journey's old
//! `Exchange`): a wrong group, KDF, key size, padding or base64 fails a known answer.

use stilra_fakes::exchange::{Exchange, decode, encode};

const MY_PUBLIC: &str = concat!(
    "wgz6t6ws3JA8eN04YNTVm+sDrz2BMDRJghD52QKQ4BA1MvcSw1ndoTgaNKwsf7Ri",
    "3SyVpFwaZ2a/aM7iIbtqRyZle7IU6XqCsws94K0ry7mT5xFPsrfZH0rKGovab0y2",
    "uJ05fRffuC/KrbagtaxNdO+L5UzU2AdxmADEFiPK13KrkGvUdbPT/4jPNnBVCoLo",
    "bVWUjqp7hau6++6WZk1N85shzZcwu2HiX3+UIvwQUKvrJHg4SG6OJaD+jSxO9Dd8",
);
const PEER_PUBLIC: &str = concat!(
    "fPBQ2O/HDmKjoZ66S/CDQUgZ8dKO7fT7UuCM44f0bjWb/A9Bmyk8AGUlpensB7Zr",
    "q0AmUgGKXMYem9LWVb7nKzVpxm+lNIW5IzNjbc6qa+0ilAff6Qi6+1BG06Nhcgvg",
    "KrYqn/TVEjlvRUVnB0Yt10jH1M8TfOg7LK146twN2o7GGFBEgh7sbWKKch7B8qiR",
    "c17sP4YSXsvlD4Co0XzhSmypHdd5Kq1czCNJFRkNe8UkfRh5Kp9rBkpUWmjYk0dz",
);
const IV: &str = "AAECAwQFBgcICQoLDA0ODw==";
const SECRET: &str = "qBBRtoW8IzadXUfQ1ME2uQ==";

fn mine() -> Exchange {
    let mut private = [0u8; 192];

    for (index, byte) in private.iter_mut().enumerate() {
        *byte = ((index * 7 + 3) % 256) as u8;
    }

    Exchange::with_private(private).expect("exchange")
}

#[test]
fn public_value_matches_python() {
    assert_eq!(mine().public(), format!("[sx-aes-1]\npublic={MY_PUBLIC}\n"));
}

#[test]
fn decrypts_a_secret_python_encrypted() {
    let mut exchange = mine();
    let text = format!("[sx-aes-1]\npublic={PEER_PUBLIC}\nsecret={SECRET}\niv={IV}\n");

    assert_eq!(
        exchange.receive(&text).expect("receive").as_deref(),
        Some("hunter2 æø".as_bytes())
    );
}

#[test]
fn first_message_without_a_secret_only_fixes_the_key() {
    let mut exchange = mine();

    assert_eq!(
        exchange
            .receive(&format!("[sx-aes-1]\npublic={PEER_PUBLIC}\n"))
            .expect("receive"),
        None
    );
}

#[test]
fn two_fresh_sides_agree() {
    let (mut caller, mut prompter) = (Exchange::new().expect("a"), Exchange::new().expect("b"));
    prompter
        .receive(&caller.public())
        .expect("prompter learns the caller");
    caller
        .receive(&prompter.public())
        .expect("caller learns the prompter");
    let sealed = prompter.seal(b"correct horse", [7; 16]).expect("seal");

    assert_eq!(
        caller.receive(&sealed).expect("open").as_deref(),
        Some(&b"correct horse"[..])
    );
}

#[test]
fn rejects_other_sections_and_corrupt_secrets() {
    let mut exchange = mine();
    assert!(exchange.receive("[other]\npublic=AA==\n").is_err());
    let corrupt = format!(
        "[sx-aes-1]\npublic={PEER_PUBLIC}\nsecret={}\niv={IV}\n",
        encode(&[1; 16])
    );
    assert!(exchange.receive(&corrupt).is_err(), "bad padding");
}

#[test]
fn base64_round_trips_every_length() {
    for length in 0..9 {
        let bytes: Vec<u8> = (0..length).map(|at: u8| at.wrapping_mul(37)).collect();

        assert_eq!(decode(&encode(&bytes)).as_deref(), Some(&bytes[..]));
    }
}
