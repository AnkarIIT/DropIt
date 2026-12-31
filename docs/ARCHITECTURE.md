# DropIt Target Architecture

Status: proposed v1 architecture, 2026-12-31. It describes where the system should go, not what every file currently does. The gap table at the end separates the two. Research evidence is in [RESEARCH.md](RESEARCH.md); sequencing is in [ROADMAP.md](../ROADMAP.md).

## 1. Product contract

**Job:** move a selection of files and folders from this device to another device, or to a small group of devices, without asking the user to understand file types, transport protocols, ports, or IP addresses.

**v1 platforms:** Android, Windows, Linux, plus a browser tab as a zero-install fallback. iOS and macOS are later.

**v1 transport promise:**

- Native-to-native on the same local network works without an internet connection or account.
- Anything involving a browser, or two devices on different networks, works through a self-hosted signalling service and TURN when a direct path cannot be established.
- Every transfer is encrypted end to end and authenticated against a peer the user confirmed. "Same Wi-Fi" is not an authentication method.
- No server stores files or file names. Signalling sees room membership and connection setup data. TURN sees traffic volume, addresses, and timing, not file contents.

**Explicit non-goals for v1:**

- Continuous folder sync (use Syncthing if that is the job).
- Cloud storage, an account system, or a social graph.
- Multi-source swarming or BitTorrent-style piece exchange.
- Remote control, clipboard sync, notification mirroring, or messaging.
- Quick Share, AirDrop, or LocalSend wire compatibility.
- Auto-opening, previewing by execution, or unpacking archives on receive.

## 2. Design rules

1. **The transport carries bytes; the session protocol owns meaning.** The same offer, accept, chunk, hash, checkpoint, and cancel logic must work over a QUIC stream or a WebRTC DataChannel.
2. **Discovery is untrusted.** mDNS, UDP, a room code, or a link only tells the app where a peer might be. Identity is established by a cryptographic handshake and confirmed by the user or a previously pinned key.
3. **Stream, stage, verify, then publish.** Data lands in a staging area. It becomes a normal file only after its size and digest match.
4. **No custom cryptography.** Use TLS 1.3, DTLS, and vetted libraries. Use BLAKE3 for file integrity. Use a standard PAKE if a typed short code has to prove knowledge, and use a transcript-bound code comparison for "check both screens" pairing.
5. **One golden path per phase.** Do not ship two half-working remote paths. Raw TCP is a development tool, not a user-facing fallback.
6. **The receiver is the security boundary.** Treat every path, size, count, name, hash, frame, and resume claim from the sender as hostile until validated.
7. **Measure before optimising.** Keep the existing CRC-32C and C/assembly code while useful, but do not add more native kernels before real-device benchmarks show where time is spent.

## 3. System view

```mermaid
flowchart TB
    subgraph DeviceA["Device A: Android / Windows / Linux / Browser"]
        UI["Shared UI"]
        API["App service API"]
        SESSION["Transfer session engine"]
        TRUST["Identity and trust store"]
        FILES["File scanner, staging, resume journal"]
        QUIC["QUIC transport"]
        WEBRTC["WebRTC DataChannel transport"]
        UI --> API --> SESSION
        SESSION --> FILES
        SESSION --> TRUST
        SESSION --> QUIC
        SESSION --> WEBRTC
    end

    subgraph Services["Optional internet services"]
        SIGNAL["Signalling: rooms, presence, SDP/ICE relay"]
        STUN["STUN"]
        TURN["TURN relay: encrypted packets only"]
    end

    DISCOVERY["mDNS / QR on the local network"]

    QUIC <-->|"TLS 1.3, direct UDP"| DeviceB["Device B: DropIt"]
    WEBRTC <-->|"DTLS + SCTP, direct or relayed"| DeviceB
    SESSION --> SIGNAL
    WEBRTC --> STUN
    WEBRTC --> TURN
    QUIC -.->|"candidate addresses only"| DISCOVERY
```

The session engine is the centre of the product. Transports are replaceable adapters. The browser uses the browser's own `RTCPeerConnection`; native apps use the same WebRTC capabilities through libdatachannel. QUIC is native-only in v1.

## 4. Choosing a path

| Situation | Transport | How endpoints are found | How the peer is authenticated | Server involvement |
|---|---|---|---|---|
| Native app to native app, same LAN | QUIC over UDP, TLS 1.3 | mDNS service `_dropit._udp.local`, QR code, or manual endpoint | QR token, transcript code comparison, or pinned identity key | None |
| Browser to anything, or anything to browser | WebRTC DataChannel, ordered and reliable | Room link/code or trusted-device rendezvous | First-transfer code comparison or pairing token, then pinned key where the platform can store one | Signalling; STUN; TURN only if direct ICE fails |
| Native app to native app, different networks | WebRTC DataChannel | Same as above | Same as above | Signalling; STUN; TURN fallback |
| Unsupported or blocked network | No path | n/a | n/a | Explain what failed and suggest a reachable network or relay |

### 4.1 Native LAN with QUIC

- Bind an ephemeral UDP port; prefer a stable default port with fallback if busy. Advertise the actual port in mDNS.
- Use `dropit/1` as the application protocol identifier. Negotiate a protocol version and reject unknown major versions before reading file metadata.
- TLS 1.3 with ephemeral certificates generated at install or first launch. The certificate's public key is bound to a long-term device identity key.
- Decided layout: one control stream for offer/accept/resume/cancel and one data stream per active file. QUIC streams carry the session protocol directly; the legacy `PD` framing layer stays only for the gated development TCP path and as the WebRTC message encoding. No custom framing on top of QUIC streams.
- mDNS records contain only what is needed to connect: service instance, port, protocol version, and a rotating instance identifier. Treat a display name from mDNS as a label, not as a verified identity.
- If multicast is blocked, offer QR and direct endpoint entry. Do not fail silently with an empty radar. QR and direct entry also fail when the access point isolates clients (common on guest and office networks); detect that case and explain it instead of showing an empty radar.

### 4.2 Browser and cross-network WebRTC

- One reliable, ordered control DataChannel and one reliable, ordered data DataChannel per peer. Cancel and accept messages must not sit behind megabytes of queued file data.
- Use 16 KiB data messages for browser compatibility. Native QUIC chunks may be larger, such as 256 KiB, because the session protocol expresses byte offsets rather than assuming one frame size.
- The signalling server relays room membership, SDP offers/answers, and ICE candidates. It never receives file names, manifests, hashes, or chunks.
- Use ICE to try local host candidates, server-reflexive candidates, and relay candidates. Prefer a direct path. Fall back to TURN when no direct path is usable.
- TURN credentials are short-lived and issued by the signalling service. Restrict relay ports and quotas. An open TURN server is not a viable free public service.
- The DTLS fingerprint alone only proves consistency with whichever SDP the signalling server delivered. For a zero-trust relay story, the first transfer must confirm a code derived from both endpoints' identity keys and the DTLS transcript, or use a pairing secret exchanged out of band. Without that step, the honest description is "trusted signalling", not end-to-end authentication.

### 4.3 Why not QUIC for remote in v1

QUIC provides encryption and streams, but QUIC by itself does not traverse home routers. Adding ICE and hole punching to QUIC is possible, yet it creates a second NAT-traversal stack that browsers cannot use. WebRTC already solves that problem and talks to browsers. Revisit QUIC for remote only if real measurements show WebRTC is the limiting factor.

## 5. Identity, pairing, and trust

### 5.1 Keys and records

- Each native installation creates a long-term Ed25519 identity key and a self-signed transport certificate. The private key lives in the platform keystore where possible: Android Keystore, Windows credential protection, or Linux Secret Service. Never put private keys in transfer history or logs.
- The device ID is a fingerprint of the identity public key. It is not a secret. Display names are user-editable labels.
- A trust record stores: device ID, public key, label, first-seen time, last-seen time, and policy (`ask`, `auto-accept`, `blocked`). `ask` is the default. Auto-accept is opt-in per device.
- A browser has no durable hardware-backed identity in v1. Its pairing lasts for the room/session, or until the user clears site data. Do not pretend a browser is a permanently trusted device.

### 5.2 First contact

There are two acceptable first-contact flows:

1. **QR pairing (preferred when a camera is available).** The receiver displays a QR code containing an endpoint hint and a fresh 128-bit one-time pairing secret. The sender scans it, both sides prove possession of the secret while binding it to the TLS/DTLS handshake transcript, and both show the same short confirmation before pinning. The secret is single-use and expires quickly.
2. **Code comparison.** Both screens show a short code derived from a hash of the ordered identity public keys, transport certificate fingerprints, and handshake transcript. The user checks that the codes match and confirms on both devices. This is a "numeric comparison" pattern, not a password. If the design later lets a user type a short code to authenticate without a second-screen comparison, use a standard PAKE such as SPAKE2+ (RFC 9382) or OPAQUE, not a homemade key derivation.

Both sides must confirm or the session fails. A code that differs is a loud warning, not something to click through. After a successful first contact, pin the peer key. Future connections use the pinned key and show a clear "new key" warning if the peer's identity changes.

### 5.3 Room links and codes

A room link is a bearer routing capability: anyone who has it can join the room and see peers. It is not a device identity, and a short room code alone should not make a transfer auto-accepted.

- Put the room token in the URL fragment so it is not sent to the web server in HTTP requests or referrer headers.
- Use a high-entropy token for links. If a short human code is shown, rate-limit attempts and expire it.
- The first transfer in a room still needs a code comparison, a QR pairing token, or a previously established trusted-device secret.
- Do not let a signalling message change a device's verified identity or display name after the authenticated channel exists.

### 5.4 Threat model

| Threat | Mitigation | Residual risk |
|---|---|---|
| Someone on the same Wi-Fi watches traffic | TLS 1.3 on QUIC, DTLS on WebRTC | Traffic analysis still reveals connection timing and approximate volume |
| Attacker spoofs mDNS or fakes a device name | mDNS is only a hint; confirm QR/code; pin keys; display "unverified" until confirmed | User can still approve the wrong code if they ignore a mismatch |
| Access point isolates clients (guest/office Wi-Fi) | Detect failed direct connections and explain the network limitation; Stage 2 adds the relayed WebRTC/TURN path | Isolated networks cannot do direct LAN QUIC; a relay would expose connection metadata |
| Malicious or compromised signalling server swaps SDP/ICE | Confirm a code bound to the end-to-end DTLS transcript and identity keys before trusting the channel | Connection metadata and timing are visible to the server |
| TURN operator inspects traffic | TURN forwards end-to-end encrypted packets | Addresses, ports, volume, and timing are visible; relay can deny service |
| Malicious sender sends `../../file`, reserved names, symlinks, or huge claims | Reject or map paths; never follow symlinks; cap counts, sizes, frames, and concurrency; check free space | Platform-specific filesystem bugs still need a security review |
| Sender's source file changes while it is being read | Re-check size and modification time after the file; fail and offer retry if either changed. Advise closing actively written files. | A streaming digest proves which bytes arrived, not that the source was a consistent snapshot. A file that changes without changing size can still be sent as a mixed version unless the writer is closed or the source is snapshotted. |
| Corrupt or replayed chunks on resume | Authenticated transport, offset checks, resume-state binding to session and destination, final digest | Local disk corruption is detected only when data is read |
| Receiver resource exhaustion | Accept prompt, per-session windows, bounded queues, disk quota check, idle timeouts | A user can still choose to accept a huge transfer |
| Untrusted received content | Never auto-open or auto-run; keep original archive files as archives; show type-neutral language | The user can still open a dangerous file themselves |

## 6. Transfer session protocol

The session protocol is versioned, transport-independent, and specified separately before implementation. This section defines the shape; the byte-level draft is [docs/PROTOCOL.md](PROTOCOL.md). The spec text is intended for publication under a permissive licence (CC0-1.0), with reference code under MIT, so third parties can implement interop.

### 6.1 Identifiers and versioning

- Every transfer gets a random 128-bit session ID. Do not reuse a 32-bit deterministic ID derived from file metadata as the identity of a resumable transfer.
- A resume token is issued by the receiver after accept and is bound to the session ID, the authenticated peer identity, the manifest digest, and the destination. A new connection with the same token continues that session.
- Every message carries a protocol version. Unknown major versions fail before any file operation.
- Control messages use strict schemas and length limits. Chunk payloads use compact binary frames. JSON is acceptable for small control messages while the protocol is young, provided limits and fuzzing exist.

### 6.2 Conversation

```mermaid
sequenceDiagram
    participant S as Sender
    participant R as Receiver
    S->>R: HELLO: protocol versions, capabilities, identity
    R->>S: HELLO_ACK: chosen version, identity, challenge
    Note over S,R: Both sides verify identity or show a matching code. Pin on first contact.
    S->>R: OFFER: session ID, total count and bytes, item pages
    R->>R: Validate paths, counts, free space; show accept sheet
    R->>S: ACCEPT: resume point or ACK window, or REJECT
    loop Each file in order
        S->>R: FILE_START: index, size, resume offset
        loop Bounded window of chunks
            S->>R: CHUNK: offset, length, bytes
            R-->>S: WINDOW_UPDATE / CHECKPOINT
        end
        S->>R: FILE_END: whole-file BLAKE3
        R->>R: Verify digest, publish staging file
        R-->>S: FILE_DONE or RETRY
    end
    S->>R: SESSION_END
    R->>S: COMPLETE or FAILED summary
```

For one-to-one transfers, files move one at a time. That keeps resume, progress, and error reporting simple. Parallel files can be added later as a scheduling choice without changing the file format.

### 6.3 Messages

| Message | Purpose | Required checks |
|---|---|---|
| `HELLO` / `HELLO_ACK` | Version and capability negotiation, identity exchange, challenge | Known protocol version; valid identity proof; transcript binding |
| `OFFER` / manifest pages | Announce count, bytes, directories, and file metadata | Page count limits; duplicate or missing indexes; integer overflow; path pre-validation |
| `ACCEPT` / `REJECT` | User decision and receiver's resume state | Resume state must match this session, manifest, and destination |
| `FILE_START` | Begin a file at an agreed offset | Index in range; offset equals receiver's checkpoint; size matches manifest |
| `CHUNK` | Carry bytes at an offset | Offset equals expected position; length below cap; never past declared size |
| `WINDOW_UPDATE` / `CHECKPOINT` | Flow control and durable progress | Receiver never grants more than its configured window; checkpoint never moves backward |
| `FILE_END` | Claimed digest at end of file | Digest equals receiver's BLAKE3 over the full file; publish only on match |
| `FILE_DONE` / `RETRY` / `SESSION_END` / `COMPLETE` | Per-file and session result | Counters match files actually published; failures name the affected items |
| `CANCEL` / `ERROR` | Stop cleanly with a machine-readable reason | Idempotent; sender cannot cancel another session; resume policy is explicit |

### 6.4 Backpressure and chunking

- The sender may have at most a small bounded amount of unacknowledged data in flight. Start with a 4 MiB window and tune with measurements. WebRTC senders must also respect the DataChannel's buffered-amount threshold and low-buffer event instead of polling in a tight loop.
- QUIC uses a 256 KiB application chunk by default. WebRTC uses 16 KiB messages. The chunk header carries an absolute offset inside the file and a session ID, so chunk size is not part of the resume identity.
- The receiver writes to disk before acknowledging a checkpoint. A checkpoint is a durable promise: after a crash, the receiver must be able to resume exactly from what it reported.
- Checkpoint frequency is a tradeoff between lost work and disk sync overhead. Start at one checkpoint per 4 MiB or every few seconds, whichever comes first, then measure.
- Chunk data is checked by the transport's authenticated encryption. BLAKE3 over the file catches disk and resume mistakes and proves the receiver got the same bytes the sender read. It does not prove the source file was a consistent snapshot; see the source-change row in the threat model. CRC-32C is optional diagnostic framing, not a security control.

### 6.5 Integrity and resume

- The sender should not hash every file before sending the first byte. Build a metadata manifest first, stream each file while hashing it, and send the digest at `FILE_END`. This keeps start-up latency low for large folder trees.
- For nested folders, send directory entries explicitly, including empty directories. Do not require a zip archive as the transport format.
- Resume state records, per session: manifest digest, destination root, every item's path, size, bytes checkpointed, completed state, and the local staging path. It must be written atomically and never point outside the staging area.
- On resume, the receiver re-opens the staging file, checks its length, and re-hashes the existing prefix before continuing. The final digest still covers the whole file. If the prefix no longer matches, discard that file and restart it from zero.
- A completed file is published with an atomic rename on the same filesystem. The destination name is chosen at publish time using the collision policy, never at accept time. A retry must not overwrite a user's existing file or a previously published file.
- Resume state belongs in the app's data directory, not buried inside the user's receive folder. Removing an old `.dropit` directory from a receive folder should never delete unrelated transfers.

## 7. Files, folders, and platform storage

### 7.1 Manifest and scanning

- Scan metadata first: relative path, type, size, and optional modification time. Do not read entire file contents just to build the initial list.
- Page large manifests. For example, send header totals first, then pages of a few thousand entries. The UI can show "scanning" and "12,480 items" before every page has arrived.
- Re-check size and modification time before and after sending each file. If either changed, fail that file with a clear retry option. A streaming digest cannot detect a same-size edit made while the file is being read, so prompt users to close actively written files or accept that a mutable source may be captured as a mixed version.
- Do not follow directory symlinks. By default, exclude symlinks, sockets, devices, and named pipes, and list what was skipped in the offer. This is safer than dereferencing an unexpected path.
- Skip junk such as DropIt's own state directory, and never include a destination folder inside itself if that would create an endless tree.

### 7.2 Safe names across operating systems

The same relative path can be legal on Linux and illegal on Windows. "Any file" must not turn into a failed transfer because of a colon or a reserved name.

- Reject absolute paths, empty paths, NUL bytes, `..`, and backslash separators in the protocol.
- On the receiver, map names that are invalid on that OS to a deterministic safe name. For example, replace characters Windows forbids with a visible escaped form, strip trailing dots and spaces, and prefix reserved device names. Keep the original name in session metadata so the UI can explain a rename.
- On case-insensitive filesystems, treat `Report.pdf` and `report.pdf` as a collision even if the manifest contains both. Add a numeric suffix at publish time.
- Respect per-component and total path length limits. On Windows, use long-path-aware APIs or a long-path-safe destination instead of failing at 260 characters.
- Normalise Unicode consistently before comparing names for collisions, but do not silently rewrite bytes of ordinary names.
- On Android, stage inside app-owned storage first. Publish through MediaStore where it fits, or through a Storage Access Framework tree the user granted for arbitrary folders. Never assume broad filesystem access.

### 7.3 Receiver validation and collision policy

- Validate every manifest path before showing the accept prompt, and validate every incoming item against the manifest again before writing it.
- Check available space for the selected items plus a small safety margin before accept. If free space is unknown, say so instead of blocking every transfer.
- Never overwrite an existing destination by default. If `photo.jpg` exists, publish as `photo (2).jpg` or ask. An overwrite option is a deliberate later feature, not a hidden default.
- Open staging files and publish targets without following symlinks. Prevent a malicious archive or pre-planted link from redirecting writes.
- Do not copy executable bits, setuid bits, or special permissions by default. Preserve modification time only if it does not cause surprising results.
- On success, show where the files went. On failure, show the exact item and whether its partial data was kept for resume.

## 8. Group sends

A send to several devices is a fan-out coordinator, not a new transport.

- The user selects recipients, reviews one offer, and sends. Each recipient gets its own session and accept prompt. One rejection does not cancel the others.
- Each recipient session has independent progress, pause, cancel, resume, and error state. The UI shows a small per-device list, not one aggregate bar that hides which device is stuck.
- Default fan-out concurrency is two recipients at a time for the same sender selection. This keeps disk reads, Wi-Fi airtime, and battery use predictable. The coordinator can open more when the link is idle, but it must be bounded.
- For a local-network group, each recipient uses its own QUIC connection. For a remote group, each uses its own WebRTC peer connection. Do not multicast file bytes at the IP layer.
- TURN bandwidth is multiplied by the number of relayed recipients. Warn or cap when relayed fan-out would be expensive. This is an operational policy, not a protocol limitation.
- The first version does not deduplicate chunks across recipients, let recipients help each other, or require recipients to be online at the same instant.

## 9. Services and deployment

### 9.1 Signalling service

Keep the existing Axum service, but treat it as a small production service, not just a local demo.

- Terminate TLS at a reverse proxy or in the service. WebSocket endpoint is `wss://` only in production.
- Use versioned JSON messages with strict size caps. Add heartbeats, idle timeouts, and cleanup for stale rate-limit entries.
- Keep room tokens high entropy, room lifetime short, and room/peer caps enforced. Rate-limit joins and signalling messages per IP and per room.
- Issue short-lived TURN credentials. Configure ICE servers through a signed or versioned config endpoint, not hard-coded values in the UI.
- Log operational counts and errors, not room tokens, SDP contents, IP addresses in long-lived logs, or file metadata. Add metrics for active rooms, join failures, relay usage, and WebSocket latency.
- Serve the static web app with sensible security headers and a content security policy. Keep the signalling and static hosting separable so the relay can scale or move independently.

### 9.2 TURN service

- Use coturn or an equivalent maintained TURN server. Restrict relaying to the ports and address ranges that are actually needed.
- Prefer direct connections. TURN is a fallback when ICE cannot find a direct path.
- Apply per-room and per-user quotas; monitor egress. For a beta with a handful of testers, a small VPS is enough. For public use, budget for relay bandwidth or let self-hosters bring their own server.
- Document that TURN sees connection metadata and volume, while file contents remain end-to-end encrypted.

### 9.3 No file server

There is no upload endpoint, no object store, and no server-side manifest. File names and chunks cross only the encrypted peer channel. The signalling server may see which two peers are negotiating a connection, and a TURN server may see how much traffic passes. That is the privacy boundary; state it in plain language in the UI and privacy page.

## 10. State and local data

| Data | Where it lives | Notes |
|---|---|---|
| Identity private key | OS keystore where available; protected app data as fallback | Never in logs, history, or syncable backups by default |
| Trusted devices and policy | App data store, with public keys only | A key change forces re-verification |
| Transfer history | Local database, last N entries or user-cleared | File names and paths are sensitive; keep local by default |
| Resume checkpoints | Local database plus staging directory on the destination filesystem | Database row points at the staging path; staging and final file must share a filesystem for atomic rename |
| Partial file data | Staging directory under app data or chosen receive root | Clean up on success, explicit discard, or expiry |
| Browser staging | OPFS or chosen directory handle | Quota and browser eviction policies apply |
| Logs and diagnostics | Local rotating files, redacted | No file contents, keys, or full room links |

A small SQLite database in the app data directory is a good fit for devices, history, and checkpoints. It gives atomic transactions and migrations without inventing a custom journal format. The staging path stays on the volume where the final file will land, so publishing is a rename rather than a cross-device copy.

## 11. Repository mapping and gaps

Verified on 2026-12-31: `cargo test --workspace` passes 13 core tests and 4 signalling tests. Those tests cover framing, CRC vectors, loopback C++ peer exchange, local TCP transfer, cancel, tamper detection, resume, and signalling room limits. They do not cover two real devices, encryption, browser end-to-end transfer, TURN, or Android lifecycle.

| Area | Current state | Gap before calling it v1-ready |
|---|---|---|
| `crates/core/src/transfer.rs` | Sequential framed transfer over any `Read + Write` stream, tested cancel and resume. Native LAN runs on plain TCP. | Plaintext and unauthenticated. 32-bit deterministic transfer ID. Writes directly to destination and can truncate an existing same-name file. No staging, atomic publish, collision policy, free-space check, manifest caps, or per-frame length cap. Resume state is stored in `<out_dir>/.dropit`; discarding partials clears every state file. Needs the v1 session protocol and a proper state store. |
| `crates/core/src/manifest.rs` | Collects files and directories, sanitises relative paths, computes BLAKE3. | `collect_files` hashes every file before `send_stream` begins, contradicting both the README and `send_stream_with_progress`'s own docstring. `transfer_id_for` also hashes the whole tree only to derive a u32 that ignores the hashes. Needs metadata-first paged manifest, streaming hashes, and a metadata-only transfer id. Name mapping is not platform-aware. Collection has no size/count limits. |
| `apps/cli/src/main.rs` | Useful `send`, `recv`, and `bench` tool. Receiver auto-accepts. | Not a user-facing secure client. Gate behind an explicit dev/insecure label or add the same pairing flow. Do not cite its loopback bench as real-device performance. |
| `crates/signaling/src/main.rs` | Axum WebSocket rooms, presence, SDP/ICE relay, join rate limit, room caps, idle expiry, embedded static site. | No TLS termination, authentication, message size limits, TURN credential issuing, metrics, or production deployment story. Transport WS ping/pong exists; application-level liveness and stale rate-limit cleanup do not. Rooms are 6-character-style codes; treat them as routing, not identity. |
| `crates/web/src/lib.rs` | Wasm UI, WebRTC DataChannel, 16 KiB sends with buffered-amount backpressure and sender-side BLAKE3, accept prompt, cancel, one-to-one flow, OPFS disk-backed receive with streaming digest verification and quota check (W1). Uses a public Google STUN server and no TURN. | No resume, no folder-tree download (per-file links), no first-transfer peer verification; senders that omit the digest are accepted unverified for backward compatibility. Receiver stages to OPFS instead of memory; downloads use disk-backed object URLs. |
| `apps/tauri/src/main.rs` | Desktop shell with native receive listener, accept/decline, cancel, progress and done events. UI reuses the Wasm bundle. | Native send from the UI is not implemented. Only TCP receive exists. No folder picker, SAF/MediaStore handling, foreground-service lifecycle, Android timeout handling, or Windows/Linux packaging proof. |
| `native/cpp/webrtc_peer.cpp` | C ABI with a loopback backend used by tests and a partial optional libdatachannel path. | Default build and tests never exercise real libdatachannel, SDP/ICE, DataChannels, or browser interop. Complete this only when native WebRTC becomes the active phase. |
| `native/c` and `native/asm` | Framing and CRC-32C with x86_64 and aarch64 kernels; tested. | Not a security feature. Keep, but do not expand before profiling. |
| Tests and CI | 17 Rust tests pass locally. No CI workflow in the repository at the time of this review. | Add CI for formatting, tests, wasm build, and platform builds. Add protocol conformance, fuzz/property tests, real-device E2E, NAT matrix, and performance regression tests. |
| Docs | README and ROADMAP had overstated a few claims. | README is corrected alongside this plan. Keep the roadmap outcome-based and update it only after exit criteria pass. |

## 12. Library direction

Pinned versions are an implementation decision, not a commitment in this document. The direction is:

| Need | Likely choice | Why |
|---|---|---|
| QUIC and TLS 1.3 | `quinn` with `rustls` and `rcgen` | Pure Rust, mature QUIC API, straightforward async streams |
| Native WebRTC | libdatachannel behind the existing C ABI; evaluate a Rust WebRTC crate only if the C++ build blocks Android or Windows CI | Reuses existing direction, but needs a real cross-platform build spike |
| Browser transport | Browser `RTCPeerConnection` and `RTCDataChannel` | Only supported way to do peer-to-peer from a normal tab |
| Discovery | mDNS crate with explicit Android platform testing | Avoid a discovery implementation that only works on desktop |
| Integrity | `blake3` | Fast, already used, good streaming API |
| Public-key signatures and fingerprints | vetted Rust crates such as `ed25519-dalek` and `sha2`; never hand-rolled primitives | Standard, reviewable building blocks |
| Local state | SQLite via `rusqlite` or `sqlx`, with app-data staging directories | Transactions and migrations for trust, history, and checkpoints |
| Key storage | `keyring` on desktop, Android Keystore plugin or native glue on Android | Keep long-term private keys out of plain JSON |
| TURN | coturn, short-lived credentials via the signalling service | Maintained, self-hostable, standard |
| File pickers and Android storage | Tauri dialog/fs plugins where they fit; native SAF/MediaStore glue for Android scoped storage | The browser file input is not enough for a real Android app |

## 13. What not to build yet

- Do not add more assembly kernels, a custom congestion controller, or a new binary serialization format before measuring the current path.
- Do not add QUIC for remote native-to-native traffic until WebRTC has real relay usage data and a NAT test matrix.
- Do not implement Quick Share compatibility inside the v1 core. If added later, isolate it as an adapter with its own build flag and licence review.
- Do not add continuous sync, accounts, or cloud storage. They change the product and the privacy model.
- Do not give the browser a promise of unlimited size before testing browser storage quotas on real devices.
- Do not put the TURN server on the same public host with open credentials. Relay abuse is a cost and reputation risk.
