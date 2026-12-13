//! The versioned, CRC-guarded payload container (design §3). Format-agnostic — shared by every
//! object-format reader. Moved verbatim from the Phase-1 `bundle.rs`.

use crate::ast::EntryRole;

const MAGIC: [u8; 8] = *b"PHORJ\0\0\0";
const CONTAINER_VERSION: u16 = 1;
const HEADER_LEN: u16 = 32;

/// CRC-32 (IEEE 802.3, reflected, poly 0xEDB88320), bitwise — std-only, no static table.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Build the payload container for `source` at the default (secure) profile, [`Profile::Release`].
/// Layout per design §3: magic | version | header_len | kind | comp | enc | flags | len |
/// payload_crc32 | header_crc32(over [0..28)) | payload.
pub fn encode_container(source: &[u8]) -> Vec<u8> {
    encode_container_with(source, crate::profile::Profile::Release)
}

/// Build the payload container for `source`, baking `profile` into the `flags` byte's bit 0 (M-DX S0).
/// `Release` sets bit 0 = 0, so a pre-profile artifact (flags `0`) decodes as `Release` — the secure
/// default. The role is [`EntryRole::Cli`]; [`encode_container_baked`] chooses it.
pub fn encode_container_with(source: &[u8], profile: crate::profile::Profile) -> Vec<u8> {
    encode_container_baked(
        source,
        Baked {
            profile,
            role: EntryRole::Cli,
        },
    )
}

/// What a built artifact was built to do, as its container's `flags` byte carries it: the build
/// profile in bit 0 (M-DX S0) and the role in bit 1 (DEC-653 (a): set = serve the `Web` entry, clear =
/// run the `Cli` entry). Both clear is what every artifact built before either existed carries, so
/// those decode as Release + Cli, which is what they did. This is the only place either is chosen; an
/// env var or the artifact's argv cannot flip them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Baked {
    pub profile: crate::profile::Profile,
    pub role: EntryRole,
}

/// The `flags` bit that marks a `Web`-role artifact (bit 0 is the profile).
const ROLE_WEB_BIT: u8 = 0b10;

impl Baked {
    fn to_flags(self) -> u8 {
        let role = match self.role {
            EntryRole::Cli => 0,
            EntryRole::Web => ROLE_WEB_BIT,
        };
        self.profile.to_flag_bit() | role
    }

    fn from_flags(flags: u8) -> Self {
        Baked {
            profile: crate::profile::Profile::from_flags(flags),
            role: if flags & ROLE_WEB_BIT == 0 {
                EntryRole::Cli
            } else {
                EntryRole::Web
            },
        }
    }
}

/// `payload_kind` 0: one UTF-8 source, run as a loose file (every artifact built before DEC-746 (1a)).
pub const KIND_SOURCE: u8 = 0;
/// `payload_kind` 1: a project archive ([`crate::bundle::archive::Archive`], DEC-746 (1a)).
pub const KIND_ARCHIVE: u8 = 1;

/// Build the payload container for `source` with `baked` in its `flags` byte.
pub fn encode_container_baked(source: &[u8], baked: Baked) -> Vec<u8> {
    encode_container_kind(KIND_SOURCE, source, baked)
}

/// Build the payload container for a payload of `kind` ([`KIND_SOURCE`] or [`KIND_ARCHIVE`]).
pub fn encode_container_kind(kind: u8, source: &[u8], baked: Baked) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN as usize + source.len());
    out.extend_from_slice(&MAGIC); // 0..8
    out.extend_from_slice(&CONTAINER_VERSION.to_le_bytes()); // 8..10
    out.extend_from_slice(&HEADER_LEN.to_le_bytes()); // 10..12
    out.push(kind); // 12 payload_kind
    out.push(0); // 13 compression = none
    out.push(0); // 14 encryption = none
    out.push(baked.to_flags()); // 15 flags — bit 0 = profile (Dev=1), bit 1 = role (Web=1)
    out.extend_from_slice(&(source.len() as u64).to_le_bytes()); // 16..24
    out.extend_from_slice(&crc32(source).to_le_bytes()); // 24..28 payload_crc32
    let header_crc = crc32(&out[0..28]); // 28..32 header_crc32
    out.extend_from_slice(&header_crc.to_le_bytes());
    out.extend_from_slice(source); // 32..
    out
}

/// Validate + extract the source bytes from a container blob. Returns `None` on any malformed,
/// tampered, truncated, or unsupported-version/kind input — callers fall through to the CLI.
pub fn decode_container(blob: &[u8]) -> Option<Vec<u8>> {
    decode_container_full(blob).map(|(src, _profile)| src)
}

/// Like [`decode_container`] but also returns what the `flags` byte bakes in ([`Baked`]: the profile,
/// M-DX S0, and the role, DEC-653). The payload is raw: its kind is [`decode_container_kind`]'s.
pub fn decode_container_full(blob: &[u8]) -> Option<(Vec<u8>, Baked)> {
    decode_container_kind(blob).map(|(_, payload, baked)| (payload, baked))
}

/// The container's `payload_kind`, raw payload and [`Baked`] flags. A shipped artifact's entry point
/// uses this to choose what it loads and does.
pub fn decode_container_kind(blob: &[u8]) -> Option<(u8, Vec<u8>, Baked)> {
    if blob.len() < HEADER_LEN as usize || blob[0..8] != MAGIC {
        return None;
    }
    if u16::from_le_bytes([blob[8], blob[9]]) > CONTAINER_VERSION {
        return None; // artifact built for a newer phorj
    }
    let header_len = u16::from_le_bytes([blob[10], blob[11]]) as usize;
    if header_len < HEADER_LEN as usize || header_len > blob.len() {
        return None;
    }
    let header_crc = u32::from_le_bytes([blob[28], blob[29], blob[30], blob[31]]);
    if crc32(&blob[0..28]) != header_crc {
        return None; // can't trust payload_len from a corrupt header
    }
    let kind = blob[12];
    if kind > KIND_ARCHIVE {
        return None; // a payload kind of a newer phorj
    }
    // `usize::try_from`, not `as usize`: on a 32-bit target a >4 GiB `payload_len` would silently
    // truncate, and the truncated value could pass the `end > blob.len()` bounds check below while
    // the real length overruns the blob. `try_from` rejects a value that does not fit `usize`.
    let payload_len = usize::try_from(u64::from_le_bytes(blob[16..24].try_into().ok()?)).ok()?;
    let payload_crc = u32::from_le_bytes([blob[24], blob[25], blob[26], blob[27]]);
    let end = header_len.checked_add(payload_len)?;
    if end > blob.len() {
        return None;
    }
    let payload = &blob[header_len..end];
    if crc32(payload) != payload_crc {
        return None;
    }
    Some((kind, payload.to_vec(), Baked::from_flags(blob[15])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_known_vector() {
        // Canonical CRC-32 of "123456789" is 0xCBF43926.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn container_round_trips() {
        let src = b"import Core.Output; function main() -> void { Output.printLine(\"hi\"); }";
        let blob = encode_container(src);
        assert_eq!(decode_container(&blob).as_deref(), Some(&src[..]));
    }

    #[test]
    fn profile_round_trips_and_defaults_to_release() {
        use crate::profile::Profile;
        // Default encoder → Release (secure default); flags byte 0.
        let rel = encode_container(b"x");
        assert_eq!(rel[15], 0);
        assert_eq!(
            decode_container_full(&rel).map(|(p, b)| (p, b.profile)),
            Some((b"x".to_vec(), Profile::Release))
        );
        // Explicit Dev sets bit 0.
        let dev = encode_container_with(b"x", Profile::Dev);
        assert_eq!(dev[15], 1);
        assert_eq!(
            decode_container_full(&dev).map(|(p, b)| (p, b.profile)),
            Some((b"x".to_vec(), Profile::Dev))
        );
        // A pre-profile artifact (all-zero flags) is Release, not accidentally Dev.
        assert_eq!(
            decode_container_full(&rel).unwrap().1.profile,
            Profile::Release
        );
    }

    #[test]
    fn an_artifact_with_clear_flags_is_release_and_cli() {
        use crate::profile::Profile;
        // What every artifact built before the role bit carries: it ran its Cli entry, and still does.
        let blob = encode_container(b"x");
        assert_eq!(blob[15], 0);
        let want = Baked {
            profile: Profile::Release,
            role: EntryRole::Cli,
        };
        assert_eq!(decode_container_full(&blob).unwrap().1, want);
    }

    #[test]
    fn profile_and_role_round_trip_without_clobbering_each_other() {
        use crate::profile::Profile;
        for profile in [Profile::Release, Profile::Dev] {
            for role in [EntryRole::Cli, EntryRole::Web] {
                let baked = Baked { profile, role };
                let blob = encode_container_baked(b"x", baked);
                assert_eq!(decode_container_full(&blob), Some((b"x".to_vec(), baked)));
            }
        }
        let web = Baked {
            profile: Profile::Release,
            role: EntryRole::Web,
        };
        assert_eq!(encode_container_baked(b"x", web)[15], 0b10);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut blob = encode_container(b"x");
        blob[0] = b'Q';
        assert_eq!(decode_container(&blob), None);
    }

    #[test]
    fn rejects_tampered_payload() {
        let mut blob = encode_container(b"abcd");
        let last = blob.len() - 1;
        blob[last] ^= 0xFF;
        assert_eq!(decode_container(&blob), None);
    }

    #[test]
    fn rejects_tampered_header() {
        let mut blob = encode_container(b"abcd");
        blob[16] ^= 0xFF; // corrupt payload_len -> header_crc mismatch
        assert_eq!(decode_container(&blob), None);
    }

    #[test]
    fn rejects_truncated() {
        let blob = encode_container(b"abcd");
        assert_eq!(decode_container(&blob[..20]), None);
        assert_eq!(decode_container(&[]), None);
    }

    #[test]
    fn rejects_future_version() {
        let mut blob = encode_container(b"abcd");
        blob[8] = 2; // container_version = 2
        blob[9] = 0;
        // header_crc now stale -> rejected (also future-version guard would catch it)
        assert_eq!(decode_container(&blob), None);
    }

    /// DEC-746 (1a): the kind byte round-trips; a kind newer than the archive is refused even when
    /// its header CRC is right, so an old binary never misreads a newer payload.
    #[test]
    fn payload_kind_round_trips_and_a_newer_kind_is_refused() {
        let baked = Baked::from_flags(0);
        let blob = encode_container_kind(KIND_ARCHIVE, b"xy", baked);
        assert_eq!(
            decode_container_kind(&blob).map(|(k, p, _)| (k, p)),
            Some((KIND_ARCHIVE, b"xy".to_vec()))
        );
        let newer = encode_container_kind(KIND_ARCHIVE + 1, b"xy", baked);
        assert_eq!(decode_container_kind(&newer), None);
    }
}
