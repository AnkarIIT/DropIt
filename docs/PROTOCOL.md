# DropIt Session Protocol — draft v0.1

Status: **draft for Stage 0 review.** Not implemented yet. The current
codebase runs a legacy `PD` framing protocol over plain TCP (development
only, gated behind `--insecure-dev`) and a JSON control protocol over
WebRTC DataChannels (browser path). This document specifies the replacement
session protocol used over QUIC (native LAN, Stage 1) and WebRTC
(remote/browser, Stage 2).

Normative language: MUST / MUST NOT / SHOULD / MAY (RFC 2119 style).
Rationale lives in [ARCHITECTURE.md](ARCHITECTURE.md); evidence in
[RESEARCH.md](RESEARCH.md); sequencing in [ROADMAP.md](../ROADMAP.md).

## 1. Scope and design rules

- One session protocol, two transports. Message semantics MUST NOT depend
  on the transport; only framing and size limits do.
- The transport carries bytes; this protocol owns meaning.
- The receiver is the security boundary: every field from the sender is
  hostile until validated (ARCHITECTURE.md §2 rule 6).
- JSON is acceptable for control messages while the protocol is young,
  provided strict schemas, size caps, and fuzz guards exist. Chunk payloads
  are always compact binary.
- This spec text is intended for publication under CC0-1.0; reference code
  under MIT.

## 2. Transports and stream layout

### 2.1 QUIC (native, Stage 1)

- ALPN identifier: `dropit/1`.
- TLS 1.3 mandatory; the certificate public key binds to the long-term
  device identity key (ARCHITECTURE.md §5.1).
- **Control stream:** the first bidirectional stream opened by the sender,
  carrying all control messages (§4) as length-prefixed frames.
- **Data streams:** one bidirectional stream per active file, opened by the
  sender on demand, carrying `CHUNK` frames only (§5). Resetting either
  direction of a data stream cancels that file; the control stream remains.
- No custom framing on top of QUIC streams beyond the frame header in §3;
  QUIC already provides ordering, flow control, and AEAD.

### 2.2 WebRTC DataChannel (browser and remote, Stage 2)

- One ordered, reliable **control** DataChannel and one ordered, reliable
  **data** DataChannel per peer (ARCHITECTURE.md §4.2). Accept/cancel
  messages MUST NOT queue behind megabytes of file data.
- DataChannel binary messages use the same §3 header; the whole message
  MUST stay ≤ 16 KiB for browser compatibility.
- QUIC chunks default to 256 KiB and WebRTC to 16 KiB. The `CHUNK` frame
  carries an absolute file offset, so chunk size is not part of resume
  identity.

### 2.3 Legacy TCP (development only)

- The existing `PD\x01` framing (`native/c/framing.c`) stays available for
  the gated CLI development path and tests. It MUST NOT appear in any
  user-facing build (ROADMAP Stage 0). Its frame header has no length cap
  today; the session protocol (§3, §6) fixes that.

## 3. Frame header (binary)

All frames share this header; the payload follows immediately.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 2 | magic | `DI` (0x44 0x49) |
| 2 | 1 | version | 0x01 for this draft |
| 3 | 1 | type | §4 message type |
| 4 | 4 | payload_len | u32 LE; caps in §6 |

- Payload integers are little-endian; strings are UTF-8 without NUL bytes.
- A receiver MUST reject an unsupported magic or version with
  `ERROR/BAD_VERSION` (or a QUIC stream error) before reading payloads.
- Control JSON payloads MUST be ≤ 64 KiB. Parsers MUST be fuzz-guarded.
- Implementations MUST enforce `payload_len` against the §6 caps *before*
  allocating: the legacy reader allocates straight from the wire value.

## 4. Control messages (JSON payload)

| type | name | direction | purpose |
|---|---|---|---|
| 0x01 | HELLO | sender→receiver | versions, capabilities, identity, challenges |
| 0x02 | HELLO_ACK | receiver→sender | chosen version, identity, challenge |
| 0x03 | OFFER | sender→receiver | session header + manifest totals |
| 0x04 | OFFER_PAGE | sender→receiver | manifest page (≤ 2000 entries) |
| 0x05 | ACCEPT | receiver→sender | verdict, resume token, window |
| 0x06 | REJECT | receiver→sender | reason code |
| 0x07 | FILE_START | sender→receiver | index, size, offset |
| 0x08 | CHUNK | sender→receiver | binary; data streams only (§5) |
| 0x09 | WINDOW_UPDATE | receiver→sender | additional credit (bytes) |
| 0x0A | CHECKPOINT | receiver→sender | durable progress ack |
| 0x0B | FILE_END | sender→receiver | claimed BLAKE3 hex digest |
| 0x0C | FILE_DONE | receiver→sender | published path, rename flag |
| 0x0D | RETRY | receiver→sender | index, reason |
| 0x0E | CANCEL | either→either | idempotent stop |
| 0x0F | ERROR | either→either | code + message |
| 0x10 | SESSION_END | sender→receiver | no more files |
| 0x11 | COMPLETE | receiver→sender | per-session summary |

### 4.1 HELLO / HELLO_ACK

```json
{ "t": "HELLO", "versions": [1], "caps": ["resume", "paged-manifest"],
  "device_id": "hex", "identity_key": "base64(ed25519-pub)",
  "label_hint": "…", "challenge": "base64(32 random bytes)",
  "pairing": { "mode": "pin | qr | code", "proof": "base64" } }
```

- `device_id` = lowercase hex of BLAKE3 over the identity public key
  (a fingerprint, not a secret).
- `pairing.mode`:
  - `pin` — peer key already trusted; `proof` omitted. A changed key after
    pinning is a loud `ERROR/NEW_KEY` warning, never a silent accept.
  - `qr` — the receiver displayed a QR containing an endpoint hint plus a
    fresh 128-bit one-time secret. Both sides send
    `proof = HMAC-SHA256(secret, HELLO ‖ HELLO_ACK transcript)`, binding
    the secret to the handshake transcript. The secret is single-use and
    expires quickly.
  - `code` — both screens show a short authentication string (SAS) and the
    user confirms both:
    `sas = 6 digits (decimal) from BLAKE3(sorted device_ids ‖ challenges ‖ identity keys)`.
    A mismatch MUST abort. If a flow ever needs a typed code without
    second-screen comparison, use a standard PAKE (SPAKE2+ / OPAQUE),
    never a homemade key derivation (ARCHITECTURE.md §5.2).
- An unknown major version → `ERROR/BAD_VERSION`, closed before any file
  operation.

### 4.2 OFFER / OFFER_PAGE (metadata-first manifest)

OFFER header:

```json
{ "t": "OFFER", "session_id": "base64(16 random bytes)",
  "manifest_pages": 12, "files": 23450, "dirs": 1200, "bytes": 9876543210,
  "digest": "hex(blake3 over canonical JSON of all entries, streamed)" }
```

- The manifest digest is computed by the sender while scanning (streamed),
  so first-byte latency stays low for large trees (ARCHITECTURE.md §6.5).
- Each page:

```json
{ "t": "OFFER_PAGE", "index": 0,
  "entries": [ { "path": "a/b.txt", "type": "file", "size": 123,
                 "mtime": 1735689600 } ],
  "skipped": [ { "path": "link", "reason": "symlink" } ] }
```

- `type` is `file` or `dir`; empty directories get explicit `dir` entries;
  symlinks, sockets, devices, and pipes are excluded and listed in
  `skipped` (ARCHITECTURE.md §7.1).
- Paths: `/` separators, relative, no `..`, no absolute paths, no `\` or
  NUL; per component ≤ 255 bytes; full path ≤ 4096 bytes. A violation
  rejects the whole offer with `ERROR/PATH_UNSAFE` (a receiver MAY reject
  the single entry instead; the behaviour MUST be consistent and MUST
  report which item was rejected).

### 4.3 ACCEPT and the resume token

```json
{ "t": "ACCEPT", "session_id": "…",
  "resume": { "token": "base64url(32)", "file": 3, "offset": 536870912 },
  "window": 4194304 }
```

- The token is issued by the receiver after the user accepts and binds
  `session_id ‖ receiver device_id ‖ manifest digest ‖ destination root ‖
  receiver nonce` under BLAKE3. A new connection presenting the token
  continues that session only while the manifest digest and destination
  still match (ARCHITECTURE.md §6.1).
- `window` is the initial in-flight credit in bytes (§6.3).
- REJECT carries a reason code; rejection is final for that session.

### 4.4 FILE lifecycle

- FILE_START: `{ "index": 3, "size": 1073741824, "offset": 536870912 }`.
  The receiver checks the index is in range, the offset equals its
  checkpoint, and the size matches the manifest entry — otherwise
  `RETRY`/`ERROR`.
- FILE_END: `{ "index": 3, "blake3": "hex digest of the whole file" }`.
  The receiver verifies against its own streaming hash. On mismatch it
  discards the staged file, resets that file's progress, and sends `RETRY`
  (the sender re-sends the file from zero). On match it publishes (atomic
  rename on the same filesystem; the collision suffix is chosen at publish
  time, never at accept time) and sends FILE_DONE.
- CHECKPOINT: recommended every ~4 MiB or few seconds. The receiver MUST
  have durably written progress before acknowledging more data; after a
  crash it resumes exactly from what it acknowledged
  (ARCHITECTURE.md §6.4).

## 5. CHUNK (binary, data streams)

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | file offset (u64 LE, absolute) |
| 8 | 4 | payload length (u32 LE) |
| 12 | … | bytes |

- Offsets MUST equal the receiver's expected position; a gap or overlap is
  `ERROR/CHECKPOINT_MISMATCH`.
- Payload length ≤ the chunk cap (§6.2) and never past the declared file
  size.
- Over QUIC, per-chunk CRC is optional diagnostics only; QUIC's AEAD plus
  the FILE_END BLAKE3 are the security controls (ARCHITECTURE.md §6.4).

## 6. Limits (receiver enforces; sender MUST respect)

| Limit | Default | Notes |
|---|---|---|
| Protocol major version | 1 | unknown major fails before file ops |
| Control JSON payload | 64 KiB | fuzz-guarded parsers |
| Chunk payload | 256 KiB (QUIC) / 16 KiB (WebRTC) | absolute offsets decouple size from resume |
| In-flight window | 4 MiB | WINDOW_UPDATE grants credit; the receiver never exceeds its configured cap |
| Manifest pages | ≤ 10 000 | the OFFER header declares the count |
| Entries per page | ≤ 2 000 | duplicate or missing indexes are rejected |
| Files per session | ≤ 100 000 | plus directories; the UI reports the cap |
| Checkpoint cadence | every 4 MiB or ~5 s | tune by measurement |
| Idle timeout | implementation-defined | both sides close stalled sessions |

## 7. Error codes

`BAD_VERSION`, `BAD_IDENTITY`, `NEW_KEY`, `SAS_MISMATCH`, `PAIRING_EXPIRED`,
`PATH_UNSAFE`, `LIMIT_EXCEEDED`, `NO_SPACE`, `CHECKPOINT_MISMATCH`,
`DIGEST_MISMATCH`, `CANCELLED`, `DECLINED`, `INTERNAL`.

ERROR payload: `{ "t": "ERROR", "code": "…", "message": "…", "session_id": "…" }`.
CANCEL is idempotent and MUST NOT allow one peer to cancel another's
session (session_id check).

## 8. Versioning and evolution

- Every message carries the version (frame header plus HELLO negotiation).
- Minor evolution: new optional fields and capabilities; old peers ignore
  unknown caps. Breaking changes bump the major version.
- The spec file is versioned alongside the code. Test vectors (golden
  HELLO/SAS, frame encode/decode, path sanitising, manifest digest, resume
  token) are added as Rust tests when the spec is implemented and become
  the conformance suite.

## 9. Open decisions for Stage 0 review

1. SAS presentation: 6 digits vs 4 emoji (digits are easier to say aloud;
   emoji are easier to eyeball). Recommendation: digits for v1.
2. QUIC data streams: one bidirectional stream per file (recommended) vs a
   single multiplexed framed stream. Affects only §2.1, not message
   semantics.
3. Checkpoint journal: SQLite in app data (ARCHITECTURE.md §10,
   recommended) vs append-only JSONL.
4. Whether CHECKPOINT acks are per-file or per-session in v1.
5. Group-send message extensions (fan-out coordinator): deferred to
   Stage 3; reserve capability names now.