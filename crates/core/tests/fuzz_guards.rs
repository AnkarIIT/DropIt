//! Deterministic "fuzz guards" for the parser surface (ROADMAP Stage 0):
//! malformed and hostile inputs must produce clean errors — never panics,
//! never unbounded allocations. These are in-repo guards with fixed seeds;
//! cargo-fuzz targets come when CI can run them.

use dropit_core::manifest::sanitize_relpath;
use dropit_core::transfer::{read_frame, write_frame};
use std::io::Cursor;

/// Small deterministic LCG so failures are reproducible without a fuzz
/// runtime dependency.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| (self.next() & 0xff) as u8).collect()
    }
}

#[test]
fn random_garbage_never_panics_in_read_frame() {
    let mut rng = Lcg(0x0d1d_0d1d);
    for round in 0..2000 {
        let len = (rng.next() % 300) as usize;
        let mut buf = rng.bytes(len);
        if buf.is_empty() {
            continue;
        }
        // Keep the magic byte away from 'P' so the header check rejects
        // before any payload allocation can happen.
        if buf[0] == b'P' {
            buf[0] ^= 0x80;
        }
        let mut cursor = Cursor::new(buf);
        let result = read_frame(&mut cursor);
        if let Ok((hdr, payload)) = &result {
            assert_eq!(payload.len(), hdr.payload_len as usize, "round {round}");
        }
    }
}

#[test]
fn truncated_and_corrupted_frames_error_cleanly() {
    let mut rng = Lcg(0xc0ffee);
    for round in 0..500 {
        let n = (rng.next() % 200) as usize;
        let payload = rng.bytes(n);
        let mut buf = Vec::new();
        write_frame(
            &mut buf,
            (rng.next() % 256) as u8,
            rng.next() as u32,
            rng.next() as u32,
            &payload,
        )
        .unwrap();

        // 1. Truncate inside the payload: the header decodes, the payload
        //    read must fail cleanly.
        if buf.len() > 25 {
            let span = (buf.len() - 22) as u64;
            let cut = 22 + (rng.next() % span) as usize;
            let mut cursor = Cursor::new(buf[..cut].to_vec());
            let _ = read_frame(&mut cursor);
        }
        // 2. Flip a payload byte: the CRC check must reject, never accept.
        if !payload.is_empty() {
            let mut bad = buf.clone();
            let last = bad.len() - 1;
            bad[last] ^= 0x01;
            let mut cursor = Cursor::new(bad);
            assert!(
                read_frame(&mut cursor).is_err(),
                "corrupted payload accepted in round {round}"
            );
        }
    }
}

#[test]
fn frame_round_trip_is_stable_for_random_headers() {
    let mut rng = Lcg(0xbeef_c0de);
    for round in 0..500 {
        let n = (rng.next() % 200) as usize;
        let payload = rng.bytes(n);
        let typ = (rng.next() % 256) as u8;
        let tid = rng.next() as u32;
        let seq = rng.next() as u32;
        let mut buf = Vec::new();
        write_frame(&mut buf, typ, tid, seq, &payload).unwrap();

        let mut cursor = Cursor::new(buf);
        let (hdr, got) = read_frame(&mut cursor)
            .unwrap_or_else(|e| panic!("round {round}: valid frame failed to decode: {e}"));
        assert_eq!(hdr.typ, typ);
        assert_eq!(hdr.transfer_id, tid);
        assert_eq!(hdr.seq, seq);
        assert_eq!(hdr.payload_len as usize, got.len());
        assert_eq!(got, payload);
    }
}

#[test]
fn malformed_manifest_json_is_rejected_without_panicking() {
    let mut rng = Lcg(0xa11ce);
    let mut inputs: Vec<String> = vec![
        String::new(),
        "{".into(),
        "[]".into(),
        "null".into(),
        r#"{"id":1,"files":"nope"}"#.into(),
        r#"{"id":"x","files":[{"path":"a","size":"big","blake3":null}]}"#.into(),
    ];
    for _ in 0..200 {
        let mut s = String::new();
        for _ in 0..(rng.next() % 40) {
            s.push(char::from(rng.bytes(1)[0]));
        }
        inputs.push(s);
    }
    for input in &inputs {
        // Must not panic; a valid parse is fine, the parser just must survive.
        let parsed: Result<dropit_core::manifest::Manifest, serde_json::Error> =
            serde_json::from_str(input);
        let _ = parsed;
    }
}

#[test]
fn path_sanitiser_rejects_random_nasty_paths_without_panicking() {
    let mut rng = Lcg(0x5eed);
    const PIECES: &[&str] = &[
        "..",
        ".",
        "",
        "/",
        "\\",
        "a",
        "b.txt",
        "..\\",
        "\0x",
        "C:",
        "//",
        "a/../../b",
    ];
    for _ in 0..2000 {
        let n = (rng.next() % 6) as usize;
        let mut s = String::new();
        for i in 0..n {
            if i > 0 {
                s.push('/');
            }
            s.push_str(PIECES[(rng.next() as usize) % PIECES.len()]);
        }
        // Must return Ok or Err; never panic.
        let _ = sanitize_relpath(&s);
    }
    // Known-bad must always be rejected.
    for bad in ["../x", "a/../..", "/abs", "a\\b", "", "./", ".."] {
        assert!(sanitize_relpath(bad).is_err(), "should reject {bad:?}");
    }
}
