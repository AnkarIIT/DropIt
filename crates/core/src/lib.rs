//! DropIt shared core: Rust transfer engine calling into the native
//! C (framing/CRC dispatch), Assembly (CRC-32C kernels) and C++ (peer
//! session) layers via the ABI in native/include/dropit.h.

pub mod ffi;
pub mod manifest;
pub mod transfer;

pub use transfer::{
    discard_partial_transfer, recv_stream, recv_stream_with_cancel, recv_stream_with_progress,
    send_stream, send_stream_with_progress, transfer_id_for, RecvProgress, SendProgress,
    TransferError, TransferReport, STATE_DIR,
};

/// Generate a short room code (e.g. for dropit web pairing) from the
/// operating system CSPRNG. Every symbol is drawn without modulo bias.
pub fn room_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    // 31*8 = 248 is the largest multiple of the alphabet size that fits in
    // a byte; rejecting the top 8 byte values keeps every symbol uniform.
    const UNBIASED_LIMIT: u8 = 248;
    let mut buf = [0u8; 32];
    let mut pos = buf.len(); // forces a refill on first use
    let mut code = String::with_capacity(6);
    while code.len() < 6 {
        if pos == buf.len() {
            getrandom::getrandom(&mut buf).expect("OS CSPRNG unavailable");
            pos = 0;
        }
        let b = buf[pos];
        pos += 1;
        if b >= UNBIASED_LIMIT {
            continue;
        }
        code.push(ALPHABET[(b % ALPHABET.len() as u8) as usize] as char);
    }
    code
}

pub fn device_name() -> String {
    for var in ["DROPIT_DEVICE_NAME", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(var) {
            if !v.trim().is_empty() {
                return v.trim().to_string();
            }
        }
    }
    "dropit-device".to_string()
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
        let whole = ffi::crc32c(b"hello dropit assembly");
        let chained = ffi::crc32c_chained(&[b"hello ", b"dropit ", b"assembly"]);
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

    #[test]
    fn room_codes_drawn_from_os_rng_are_effectively_unique() {
        use std::collections::HashSet;
        let codes: HashSet<String> = (0..2000).map(|_| room_code()).collect();
        // 31^6 ≈ 8.9e8 space; 2000 draws should essentially never collide.
        assert!(
            codes.len() >= 1995,
            "unexpected room-code collisions: {}",
            2000 - codes.len()
        );
    }
}
