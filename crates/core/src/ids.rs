//! Device ids, stamps, the per-device clock, version ids and entity ids (PLAN.md section 4).

use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

const BASE32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("OS random number generator");
    buf
}

/// A new device id: 12 random lowercase base32 characters.
pub fn new_device_id() -> String {
    random_bytes::<12>()
        .iter()
        .map(|b| BASE32[(b & 31) as usize] as char)
        .collect()
}

/// A random 128-bit id in hex (project ids, glossary ids).
pub fn new_random_id() -> String {
    hex::encode(random_bytes::<16>())
}

pub fn is_device_id(s: &str) -> bool {
    s.len() == 12 && s.bytes().all(|b| BASE32.contains(&b))
}

/// 16 lowercase hex characters.
pub fn is_stamp(s: &str) -> bool {
    s.len() == 16
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 32 lowercase hex characters (namespace, key and glossary ids).
pub fn is_hex_id(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `<stamp>-<device-id>`.
pub fn is_version_id(s: &str) -> bool {
    s.len() == 29 && s.as_bytes()[16] == b'-' && is_stamp(&s[..16]) && is_device_id(&s[17..])
}

pub fn format_stamp(stamp: u64) -> String {
    format!("{stamp:016x}")
}

pub fn parse_stamp(s: &str) -> Option<u64> {
    if is_stamp(s) {
        u64::from_str_radix(s, 16).ok()
    } else {
        None
    }
}

/// The device part of a version id.
pub fn version_device(id: &str) -> &str {
    id.get(17..).unwrap_or("")
}

/// Unix milliseconds encoded in a stamp's upper 48 bits.
pub fn stamp_millis(stamp: u64) -> u64 {
    stamp >> 16
}

fn now_stamp() -> u64 {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    (ms & 0xffff_ffff_ffff) << 16
}

/// A per-device clock that never goes backwards: `max(wall clock, last + 1)`.
#[derive(Debug, Clone)]
pub struct Clock {
    last: u64,
}

impl Clock {
    /// Starts from the greatest stamp this device has ever written.
    pub fn new(greatest_written: u64) -> Clock {
        Clock {
            last: greatest_written,
        }
    }

    pub fn tick(&mut self) -> u64 {
        self.last = now_stamp().max(self.last + 1);
        self.last
    }

    pub fn last(&self) -> u64 {
        self.last
    }
}

fn hash16(input: &[u8]) -> String {
    hex::encode(&Sha256::digest(input)[..16])
}

/// Namespace id: first 16 bytes of SHA-256(`"ns\0" + name`), with `"\0" + n` appended for `n > 0`.
pub fn namespace_id(name: &str, n: u32) -> String {
    let mut input = format!("ns\0{name}").into_bytes();
    if n > 0 {
        input.extend_from_slice(format!("\0{n}").as_bytes());
    }
    hash16(&input)
}

/// Key id: first 16 bytes of SHA-256(`ns id + "\0" + name`), with `"\0" + n` appended for `n > 0`.
pub fn key_id(ns_id: &str, name: &str, n: u32) -> String {
    let mut input = format!("{ns_id}\0{name}").into_bytes();
    if n > 0 {
        input.extend_from_slice(format!("\0{n}").as_bytes());
    }
    hash16(&input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_shapes() {
        let d = new_device_id();
        assert!(is_device_id(&d), "{d}");
        let mut c = Clock::new(0);
        let a = c.tick();
        let b = c.tick();
        assert!(b > a);
        let v = format!("{}-{d}", format_stamp(a));
        assert!(is_version_id(&v));
        assert_eq!(version_device(&v), d);
        assert!(!is_version_id("0193a5c2f1e80000-K3F9X2M7Q1AB"));
        assert!(is_hex_id(&key_id(
            &namespace_id("Localizable", 0),
            "home",
            0
        )));
        assert_ne!(key_id("a", "b", 0), key_id("a", "b", 1));
    }

    #[test]
    fn clock_never_goes_backwards() {
        let mut c = Clock::new(u64::MAX / 2);
        assert_eq!(c.tick(), u64::MAX / 2 + 1);
    }
}
