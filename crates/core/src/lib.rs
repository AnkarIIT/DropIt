//! PairDrop shared core: Rust transfer engine calling into the native
//! C (framing/CRC dispatch), Assembly (CRC-32C kernels) and C++ (peer
//! session) layers via the ABI in native/include/pairdrop.h.

pub mod ffi;
pub mod manifest;
pub mod transfer;

pub use transfer::{recv_stream, send_stream, TransferError, TransferReport};

/// Generate a short room code (e.g. for pairdrop web pairing).
/// Phase 1 seeds from time+pid; replace with an OS RNG before public deploy.
pub fn room_code() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_nanos() as u64) ^ ((std::process::id() as u64) << 17))
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    let mut code = String::new();
    for _ in 0..6 {
        // xorshift64*
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        let v = seed.wrapping_mul(0x2545_F491_4F6C_DD1D);
        code.push(ALPHABET[(v >> 59) as usize % ALPHABET.len()] as char);
    }
    code
}

pub fn device_name() -> String {
    for var in ["PAIRDROP_DEVICE_NAME", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    "pairdrop-device".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32c_known_vector() {
        // Standard CRC-32C check value.
        assert_eq!(ffi::crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(ffi::crc32c(b""), 0);
    }

    #[test]
    fn crc32c_chaining_matches_one_shot() {
        let whole = ffi::crc32c(b"hello pairdrop assembly");
        let chained = ffi::crc32c_chained(&[b"hello ", b"pairdrop ", b"assembly"]);
        assert_eq!(whole, chained);
    }

    #[test]
    fn framing_round_trip_via_c() {
        let header = ffi::PdHeader {
            typ: transfer::F_CHUNK,
            transfer_id: 42,
            seq: 7,
            payload_len: 5,
            crc: ffi::crc32c(b"hello"),
        };
        let bytes = ffi::encode_header(&header).unwrap();
        assert_eq!(&bytes[0..3], b"PD\x01");
        let back = ffi::decode_header(&bytes).unwrap();
        assert_eq!(back.typ, header.typ);
        assert_eq!(back.transfer_id, 42);
        assert_eq!(back.seq, 7);
        assert_eq!(back.payload_len, 5);
        assert_eq!(back.crc, header.crc);
    }

    #[test]
    fn cpp_loopback_peer_roundtrip() {
        let echoed = ffi::native_peer_loopback_roundtrip(b"hello from rust").unwrap();
        assert_eq!(echoed, b"hello from rust");
    }

    #[test]
    fn room_codes_are_six_chars() {
        let code = room_code();
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
