//! `Core.Cryptography` — password hashing (Argon2id). The FIRST module backed by an external crate
//! (RustCrypto `argon2`), admitted under `docs/specs/2026-06-27-dependency-policy.md` (the
//! audited-crypto-only exception to `std`-only). Rationale: secure password hashing demands a *vetted*
//! implementation ("never roll your own crypto"), `std` ships none, and the capability must be NATIVE
//! to Phorj's Rust backends — never delegated to the PHP transpile target. The `php` closures emit
//! `password_hash`/`password_verify` as a **peer** target; because both sides speak the standard PHC
//! string (`$argon2id$…`), a hash made by either backend verifies in the other.
//!
//! These natives are **`pure: false`** where non-deterministic: `hashPassword` uses a random salt, so
//! it is quarantined from the byte-identity oracle (tested in `tests/crypto.rs`). `verifyPassword` is
//! deterministic for a fixed `(password, hash)` pair, so it CAN appear in a byte-identity-gated
//! example (against a committed PHC hash).

use crate::native::*;
use crate::types::Ty;
use crate::value::Value;
use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};

/// `Crypto.hashPassword(string) -> string` — Argon2id over a fresh random salt; returns the standard
/// PHC string. Non-deterministic (`pure: false`). PHP: `password_hash($pw, PASSWORD_ARGON2ID)`.
pub(super) fn crypto_hash_password(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(pw)] => {
            // argon2 0.6 draws the salt itself, from the OS RNG (`getrandom`, a default feature).
            room(Params::DEFAULT.m_cost())?;
            let hash = Argon2::default()
                .hash_password(pw.as_bytes())
                .map_err(|e| format!("password hashing failed: {e}"))?
                .to_string();
            Ok(Value::Str(hash.into()))
        }
        _ => Err("Crypto.hashPassword expects (string)".into()),
    }
}

/// Is `hash` a bcrypt crypt string (`$2a$`, `$2b$`, `$2x$`, `$2y$`)? Mirrored by the PHP guard in
/// `__phorj_verify_password` (`/^\$2[abxy]\$/`).
fn is_bcrypt_hash(hash: &str) -> bool {
    let b = hash.as_bytes();
    b.len() >= 4
        && b[0] == b'$'
        && b[1] == b'2'
        && matches!(b[2], b'a' | b'b' | b'x' | b'y')
        && b[3] == b'$'
}

/// What an argon2 hash states.
struct Stated {
    algorithm: Algorithm,
    version: Version,
    params: Params,
    salt: Vec<u8>,
    digest: Vec<u8>,
}

/// The memory a call of argon2 works in.
fn room(kib: u32) -> Result<(), String> {
    crate::value::alloc::admit::<[u8; 1024]>(kib as usize)
}

/// The argon2 hash `hash` as PHP's `password_verify` takes it: `argon2i` or `argon2id`, a version (1.0 when
/// it states none), then `m`, `t` and `p` in this order and nothing else, a salt of 8 bytes or more and a
/// digest of 4 or more. `None` for any other text. The PHP twin reads the same grammar.
fn as_php_reads_it(hash: &str) -> Option<Stated> {
    let words: Vec<&str> = hash.splitn(7, '$').collect();
    let (algorithm, version, costs, salt, digest) = match words[..] {
        ["", a, v, c, s, d] => (a, v, c, s, d),
        ["", a, c, s, d] => (a, "v=16", c, s, d),
        _ => return None,
    };
    let algorithm = match algorithm {
        "argon2i" => Algorithm::Argon2i,
        "argon2id" => Algorithm::Argon2id,
        _ => return None,
    };
    let version = match version {
        "v=16" => Version::V0x10,
        "v=19" => Version::V0x13,
        _ => return None,
    };
    let mut costs = costs.split(',');
    let mut cost = |name: &str| number(costs.next()?.strip_prefix(name)?);
    let (m, t, p) = (cost("m=")?, cost("t=")?, cost("p=")?);
    let (salt, digest) = (unpadded_base64(salt)?, unpadded_base64(digest)?);
    if costs.next().is_some() || salt.len() < 8 {
        return None;
    }
    let params = Params::new(m, t, p, Some(digest.len())).ok()?;
    Some(Stated {
        algorithm,
        version,
        params,
        salt,
        digest,
    })
}

/// A number written one way only: digits, with no zero before them.
fn number(text: &str) -> Option<u32> {
    let plain = text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    if plain {
        text.parse().ok()
    } else {
        None
    }
}

/// The bytes of base64 text without padding; `None` when it is not what writing those bytes gives.
fn unpadded_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 2);
    let (mut held, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = held << 6 | u32::from(six);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    (bits < 6 && held == 0).then_some(out)
}

/// Whether two digests are the same, in a time that does not tell where they differ.
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let apart = a.iter().zip(b).fold(0, |all, (x, y)| all | (x ^ y));
    a.len() == b.len() && std::hint::black_box(apart) == 0
}

/// The most memory (KiB) a hash may ask for, and the most memory times passes: the largest settings RFC
/// 9106 and libsodium recommend, and then some. The hash states its own cost, so one from elsewhere
/// could ask for terabytes and years. The PHP twin holds the same two numbers.
const MAX_MEMORY_KIB: u64 = 2_097_152;
const MAX_WORK_KIB: u64 = 4_194_304;

/// Refuse a hash that costs too much to check, or more memory than there is.
fn admit_cost(params: &Params) -> Result<(), String> {
    let memory = u64::from(params.m_cost());
    if memory > MAX_MEMORY_KIB || memory * u64::from(params.t_cost()) > MAX_WORK_KIB {
        return Err(
            "Cryptography.verifyPassword: the hash asks for too much memory or too many passes"
                .into(),
        );
    }
    room(params.m_cost())
}

/// `Crypto.verifyPassword(string password, string hash) -> bool` — constant-time verify against a PHC
/// hash. A malformed hash string is `false` (mirrors PHP `password_verify`); a bcrypt hash FAULTS (DEC-561).
/// Deterministic. PHP: `password_verify($pw, $hash)`.
pub(super) fn crypto_verify_password(args: &[Value], _: &mut String) -> Result<Value, String> {
    match args {
        [Value::Str(pw), Value::Str(hash)] => {
            // DEC-561: bcrypt (`$2a$`/`$2b$`/`$2x$`/`$2y$` — PHP's `password_hash` default) can never
            // verify here, so `false` would be a silent wrong-password lockout. Fault, naming the cause.
            if is_bcrypt_hash(hash) {
                return Err(
                    "Cryptography.verifyPassword: unsupported hash algorithm (bcrypt) — only argon2 hashes verify"
                        .into(),
                );
            }
            crate::value::alloc::admit::<u8>(hash.len())?; // its salt and digest, decoded
            let Some(stated) = as_php_reads_it(hash) else {
                return Ok(Value::Bool(false));
            };
            admit_cost(&stated.params)?;
            let argon2 = Argon2::new(stated.algorithm, stated.version, stated.params);
            let mut digest = vec![0; stated.digest.len()];
            argon2
                .hash_password_into(pw.as_bytes(), &stated.salt, &mut digest)
                .map_err(|e| match e {
                    argon2::Error::OutOfMemory => crate::value::faults::FAULT_OUT_OF_MEMORY.into(),
                    e => format!("password verification failed: {e}"),
                })?;
            Ok(Value::Bool(same_bytes(&digest, &stated.digest)))
        }
        _ => Err("Crypto.verifyPassword expects (string, string)".into()),
    }
}

pub fn cryptography_natives() -> Vec<NativeFn> {
    vec![
        NativeFn {
            module: "Core.Cryptography",
            name: "hashPassword",
            params: vec![Ty::String],
            ret: Ty::String,
            pure: false, // random salt → quarantined from the oracle
            eval: NativeEval::Pure(crypto_hash_password),
            lift_from: &[],
            php: |a| format!("password_hash({}, PASSWORD_ARGON2ID)", parg(a, 0)),
        },
        NativeFn {
            module: "Core.Cryptography",
            name: "verifyPassword",
            params: vec![Ty::String, Ty::String],
            ret: Ty::Bool,
            pure: true, // deterministic for a fixed (password, hash) → gateable
            eval: NativeEval::Pure(crypto_verify_password),
            lift_from: &["password_verify"],
            php: |a| format!("__phorj_verify_password({}, {})", parg(a, 0), parg(a, 1)),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify(pw: &str, hash: &str) -> Result<Value, String> {
        crypto_verify_password(
            &[Value::Str(pw.into()), Value::Str(hash.into())],
            &mut String::new(),
        )
    }

    /// DEC-561: a bcrypt hash (PHP's `password_hash` default) can never verify here — only `argon2` is
    /// admitted — so answering `false` was a silent wrong-password lockout. It faults, naming the cause.
    #[test]
    fn a_bcrypt_hash_faults_instead_of_silently_failing() {
        for prefix in ["$2y$", "$2a$", "$2b$", "$2x$"] {
            let hash = format!("{prefix}10$abcdefghijklmnopqrstuuABCDEFGHIJKLMNOPQRSTUVWXYZ01234");
            let e = verify("secret", &hash).expect_err(prefix);
            assert!(e.contains("bcrypt"), "{prefix}: {e}");
        }
    }

    #[test]
    fn other_malformed_hashes_stay_false_and_argon2_still_verifies() {
        for bad in [
            "",
            "plain",
            "$2$short",
            "$1$md5$hash",
            "$2y",
            "$argon2id$garbage",
        ] {
            assert!(
                matches!(verify("x", bad), Ok(Value::Bool(false))),
                "{bad:?}"
            );
        }
        let Ok(Value::Str(h)) =
            crypto_hash_password(&[Value::Str("secret".into())], &mut String::new())
        else {
            panic!("hash");
        };
        assert!(matches!(verify("secret", &h), Ok(Value::Bool(true))));
        assert!(matches!(verify("wrong", &h), Ok(Value::Bool(false))));
    }

    /// The cost is checked before any of it is paid.
    #[test]
    fn a_hash_that_asks_for_too_much_faults() {
        let hash = |m: u64, t: u64| {
            format!("$argon2id$v=19$m={m},t={t},p=1$c29tZXNhbHQ$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
        };
        for (m, t) in [
            (MAX_MEMORY_KIB + 1, 1),
            (MAX_MEMORY_KIB, 3),
            (u64::from(u32::MAX), 1),
            (8, MAX_WORK_KIB / 8 + 1),
            (65_536, u64::from(u32::MAX)),
        ] {
            let e = verify("x", &hash(m, t)).expect_err(&hash(m, t));
            assert!(e.contains("too much memory or too many passes"), "{e}");
        }
        for (m, t) in [(8, 1), (19_456, 2), (u64::MAX, 1)] {
            assert!(
                matches!(verify("x", &hash(m, t)), Ok(Value::Bool(false))),
                "{m} {t}"
            );
        }
    }

    /// A hash of the first argon2 version states none.
    #[test]
    fn a_hash_without_a_version_is_of_the_first_one() {
        let params = Params::new(64, 1, 1, None).unwrap();
        let first = Argon2::new(Algorithm::Argon2id, Version::V0x10, params);
        let hash = first.hash_password(b"password").unwrap().to_string();
        assert!(hash.contains("$v=16$"), "{hash}");
        let bare = hash.replace("$v=16", "");
        assert!(matches!(verify("password", &hash), Ok(Value::Bool(true))));
        assert!(matches!(verify("password", &bare), Ok(Value::Bool(true))));
    }
}
