# DropIt Research Notes

Checked on 2026-12-31. This document records what the team looked at, what is worth copying, and what should not be copied into DropIt v1.

## The short version

DropIt should **not** clone Quick Share, AirDrop, or LocalSend packet by packet. It should build its own small, open protocol on top of standard encrypted transports:

- **Native app to native app on the same network:** QUIC with TLS 1.3, discovered with mDNS, authenticated with a QR scan or a short code compare, then remembered as a trusted device.
- **Anything involving a browser, or two devices on different networks:** WebRTC DataChannels, with STUN for direct connections and TURN when a direct path is impossible.
- **Discovery is only a hint. Trust comes from pairing.** A device name arriving over mDNS is not proof of identity.
- **Files stream to disk, not into RAM.** The sender should start sending quickly, and a 50 GB file should use roughly the same memory as a 50 MB file.
- **One-to-many means fan-out.** Each recipient gets an independent copy, an independent accept prompt, and an independent resume point.

The current repository has useful foundations, but its native LAN path is still a plaintext TCP development transport and its browser receiver still holds received file data in memory. Those are the first things the roadmap fixes before calling any build "secure" or "any size".

## What "any file, any size, any number" has to mean

| Requirement | Practical definition for v1 | Where it changes the design |
|---|---|---|
| Any file type | Treat bytes as bytes. Do not inspect, transcode, auto-extract, or auto-open. | No MIME-type restrictions; receiver never auto-runs a file. |
| Any size | Stream in fixed-size chunks. No whole-file buffer in memory. | Chunked I/O, backpressure, disk staging, resumable checkpoints. |
| Any number | Handle folders with many files without building one giant in-memory manifest. | Paged manifest, sequential file transfer by default, bounded queues. |
| Folders | Preserve hierarchy and empty directories. | Relative paths, explicit directory entries, path sanitising on both sides. |
| Weird names | Unicode, emoji, spaces, very long names, and names legal on one OS but not another. | Deterministic per-OS name mapping, collision handling, length limits. |
| Interruptions | Wi-Fi drops, sleep, app backgrounding, user pause/cancel. | Staging files, ACKed checkpoints, reconnect and resume. |
| Many recipients | Send one selection to up to a few devices with per-device status. | Independent sessions per recipient; bounded fan-out concurrency. |
| Special files | Regular files and directories are supported. Symlinks, sockets, device nodes, and named pipes are not portable byte containers. | Skip with a clear report by default; do not follow symlinks silently. |

"Unlimited" is a product promise about not imposing arbitrary file-type, size, or count limits. It cannot mean unlimited disk, memory, battery, or time. The UI should say what limit was hit and what to do next.

## What already exists

| Project | How it works | What is good | What DropIt should avoid or postpone |
|---|---|---|---|
| **Quick Share / Nearby Share** | Android's built-in sharing. Open implementations use BLE discovery and handshake, then move to Wi-Fi LAN, a hotspot, or Wi-Fi Direct. UKEY2 key exchange and a 4-digit PIN check protect the connection. | Best possible Android onboarding because the phone app already exists. Good lesson in transport fallback and PIN verification. | The protocol is reverse-engineered and can change without notice. Open implementations are GPL-3.0, while DropIt is MIT. Android behaviour differs by OEM and model; Wi-Fi Direct and hotspot paths are complex; there is no browser client. Treat this as a later compatibility bridge, not the core. |
| **AirDrop / OpenDrop** | Apple-only AWDL link with HTTPS, plist messages, and CPIO archives. OpenDrop reimplements the sender side. | Shows how a small offer/accept/upload exchange can feel invisible. | AWDL is Apple-specific. OpenDrop is experimental, lacks peer authentication as shipped, and is not a path to Android or Windows. |
| **LocalSend** | Cross-platform apps use HTTP(S) on port 53317, UDP multicast discovery, a prepare-upload handshake, per-file tokens, optional SHA-256 checks, and a browser download URL. | Simple, well-documented REST-style protocol. Good defaults: metadata-only preparation, per-file tokens, checksum verification, and an explicit cancel call. | Discovery is not authentication. A critical discovery spoofing flaw affected versions up to 1.17.0 and was fixed in 1.18.0. The browser download path is deliberately plain HTTP because browsers reject self-signed certificates. Both ends need the app outside that limited browser flow. Do not copy "trust the multicast packet" or an unauthenticated browser endpoint. |
| **KDE Connect** | JSON packets over TLS between paired devices, with plugins for file sharing, SFTP, clipboard, notifications, and remote input. Pairing compares a verification key. | Mature pairing and certificate-pinning model. Strong desktop integration. | The plugin surface is much larger than DropIt needs. Historically, unauthenticated UDP identity packets could spoof display information (CVE-2025-32900); the fix moves identity exchange into TLS for protocol v8. Lesson: never let discovery data override authenticated session data. |
| **Syncthing** | Continuous folder synchronisation using TLS connections, device IDs derived from certificate keys, local/global discovery, relays, and a block exchange protocol. | Excellent trust model, resumable block exchange, and relay design where the relay only forwards end-to-end encrypted data. | It is a sync product, not an ad-hoc "send this now" product. Syncing changes state continuously; DropIt should not add sync semantics to v1. |
| **croc** | CLI transfer with PAKE-protected code phrases, direct connection where possible, relay fallback, resume, and a browser client. | Proves a short human code can authenticate a key exchange and that relay fallback is practical. Good reference for room-code security and resume. | CLI-first UX; relay is core rather than a last resort. DropIt needs a GUI, QR pairing, folder browsing, and group status. |
| **PairDrop** | Browser-to-browser WebRTC with local discovery, temporary rooms, QR/6-digit pairing, and a TURN server for devices behind NAT. | Closest to DropIt's browser flow and group/room model. Shows that a no-install browser path is viable. | Browser-only, and public TURN bandwidth is a real operating cost. DropIt needs native apps, disk streaming, verifiable integrity, and a self-hostable relay story. |

## Findings that drive the design

### 1. Interoperability with built-in sharing is not a v1 feature

Quick Share and AirDrop are attractive because the other device already has the software. In practice, the open implementations are reverse-engineered, uneven across Android vendors, and carry a different licence and a much larger hardware test matrix. Building on them would make DropIt's security, UX, and release schedule depend on another vendor's undocumented behaviour.

**Decision:** ship DropIt-to-DropIt first. A Quick Share-compatible receiver can be an optional adapter after the core is stable, behind a clear experimental label.

### 2. Discovery cannot be trusted

Both the LocalSend and KDE Connect advisories came from trusting unauthenticated discovery data. Multicast and broadcast packets can be spoofed, so an attacker on the same Wi-Fi can make a laptop appear under a friendly name, or make a pending connection point at the wrong endpoint.

The fix is not "encrypt discovery". It is to treat discovery as a list of possible addresses, then authenticate the actual peer during or after the encrypted handshake.

**Decision:** use QR scanning or a short authentication string derived from the handshake transcript. Pin the peer's identity key after confirmation. Never auto-accept a transfer just because the sender is on the same LAN.

### 3. One transport does not cover every case

- WebRTC DataChannels are the only realistic way to talk directly to a normal browser tab. They run SCTP over DTLS over UDP, use ICE for NAT traversal, and can fall back to a TURN relay. TURN forwards encrypted packets; it does not need the file keys.
- QUIC gives native apps a clean TLS 1.3 byte stream with multiplexing, flow control, and connection migration. It is a good fit for native-to-native LAN transfers discovered over mDNS, where there is no browser and no SDP exchange.
- Raw TCP is simple, but it provides no encryption or authentication unless DropIt adds them. Shipping raw TCP as the LAN transport would make every transfer on a café or office network readable and modifiable.
- mDNS needs multicast to work. Guest Wi-Fi, VPNs, and some Android devices block or suppress it. A QR code, manual address, or online room must remain as fallback.

**Decision:** two transports, one session protocol. QUIC for native LAN. WebRTC for browser and cross-network paths. Raw TCP stays available only as an explicitly insecure developer tool until it is removed from user-facing paths.

### 4. NAT traversal is a product cost, not a checkbox

STUN helps two devices discover their public addresses. It does not make a connection work when both sides are behind strict NAT or a firewall. TURN relays the traffic, and the operator pays for that bandwidth. A public TURN server that anyone can use will eventually be abused or rate-limited.

**Decision:** try direct paths first. Use a self-hosted coturn deployment with short-lived credentials, quotas, and metrics. Make the relay visible in diagnostics without showing it as a scary error. Do not promise "works everywhere" until a TURN test matrix passes on real carrier and home networks.

### 5. The browser is the weakest place for "any size"

Normal browser JavaScript cannot silently write a 20 GB file straight into a user's Downloads folder. Options are:

- File System Access API (`showSaveFilePicker` / `showDirectoryPicker`) where the browser supports it and the user grants a destination.
- Origin Private File System (OPFS) as a staging area, then a normal download. Storage quota applies.
- In-memory `Blob` assembly, which is simple and exactly what DropIt does today, but does not scale to large files and dies on refresh.

**Decision:** native apps are the reliable path for very large transfers. Browser receive must move to a disk-backed sink where supported and show a clear quota message otherwise. "Streamed, never loaded into RAM" is only allowed in the docs once the browser code actually does it.

### 6. Android will limit long transfers in the background

A normal Android app does not get to run a 10-hour background transfer for free. A foreground service with the `dataSync` type is appropriate for active transfers, but on Android 15 and newer it is limited to a total of 6 hours in a 24-hour period. The service must implement `onTimeout` and stop itself promptly. When the user returns to the app, the allowance resets. Screen-off battery optimisations vary by OEM.

**Decision:** design for interruption from day one. Persist checkpoints, show a persistent notification, implement timeout handling, and resume after the user reopens the app. Keep the bright line between "active transfer" and "magic background daemon".

### 7. Native performance work is not the first bottleneck

CRC-32C assembly kernels and C framing are already present and tested. They are fine engineering, but they do not make an unauthenticated TCP stream secure, stop a browser tab from running out of memory, or make a NAT traverse itself. Optimise only after a benchmark on real Android, Windows, and Linux hardware shows the bottleneck.

**Decision:** correctness, authentication, streaming, and resume come first. Keep the existing native code where it helps. Do not expand it until profiling justifies the maintenance cost.

## Primary sources

All links were checked on 2026-12-31.

**Citation status (review pass):** RFC 9382 is SPAKE2+ (the two-factor variant); plain SPAKE2 remains a draft — ARCHITECTURE.md updated accordingly. The KDE Connect advisory (CVE-2025-32900) and the Android 15 `dataSync` timeout behaviour match the reviewer's knowledge. The LocalSend GHSA/CVE identifiers and the OPAQUE RFC number could not be re-verified online at review time; spot-check them before the documents are published.

- LocalSend Protocol v2.2: <https://github.com/localsend/protocol>
- LocalSend discovery spoofing advisory, GHSA-424h-5f6m-x63f / CVE-2025-54792: <https://github.com/localsend/localsend/security/advisories/GHSA-424h-5f6m-x63f>
- KDE Connect protocol reference: <https://github.com/KDE/kdeconnect-meta/blob/work/protocol-schemas/protocol.md>
- KDE Connect advisory, CVE-2025-32900: <https://kde.org/info/security/advisory-20250418-2.txt>
- Open Quick Share implementation and limitations: <https://github.com/ignotusbucius/open-quickshare>
- NearDrop protocol notes (reverse-engineered Nearby Share): <https://github.com/grishka/NearDrop/blob/master/PROTOCOL.md>
- OpenDrop README and limitations: <https://github.com/seemoo-lab/opendrop>
- Syncthing security principles: <https://docs.syncthing.net/users/security>
- Syncthing Block Exchange Protocol v1: <https://docs.syncthing.net/specs/bep-v1.html>
- Syncthing relaying and its security notes: <https://docs.syncthing.net/users/relaying>
- croc README: <https://github.com/schollz/croc>
- PairDrop README: <https://github.com/schlagmichdoch/PairDrop>
- RFC 8831, WebRTC Data Channels: <https://www.rfc-editor.org/rfc/rfc8831>
- RFC 8656, TURN: <https://www.rfc-editor.org/rfc/rfc8656>
- RFC 9000, QUIC: <https://www.rfc-editor.org/rfc/rfc9000>
- RFC 8446, TLS 1.3: <https://www.rfc-editor.org/rfc/rfc8446>
- RFC 6762, Multicast DNS: <https://www.rfc-editor.org/rfc/rfc6762>
- RFC 9382, SPAKE2: <https://www.rfc-editor.org/rfc/rfc9382>
- RFC 9807, OPAQUE: <https://www.rfc-editor.org/rfc/rfc9807>
- Tauri configuration, Android `minSdkVersion` default 24: <https://v2.tauri.app/reference/config/>
- Tauri Google Play guide, minimum Android 7.0 / SDK 24: <https://v2.tauri.app/distribute/google-play/>
- Android foreground service types: <https://developer.android.com/develop/background-work/services/fgs/service-types>
- Android foreground service timeouts: <https://developer.android.com/develop/background-work/services/fgs/timeout>

## Questions to settle with small spikes

These are assumptions, not settled facts. Each should be answered with a time-boxed prototype before it becomes a roadmap dependency.

1. Does libdatachannel build and connect reliably for Windows, Linux, and Android targets from the Tauri shell?
2. Which mDNS approach works on Android when multicast is awkward, and does it need an Android multicast lock or a platform network-discovery API?
3. On real mid-range Android phones, what throughput and CPU cost do QUIC and WebRTC DataChannels reach on Wi-Fi 5 and Wi-Fi 6?
4. What is the browser's practical disk-backed receive limit on Chrome, Edge, Firefox, and Android Chrome? Test OPFS quota and directory picker support.
5. What does a small self-hosted coturn deployment cost per month at expected beta usage, and which quotas stop abuse?
6. Does Android's user-initiated data transfer job fit multi-hour transfers better than a `dataSync` foreground service for DropIt's use case? (Reviewer prior: `dataSync` FGS with `onTimeout` plus durable checkpoints fits interactive transfers; WorkManager-style jobs suit deferrable work.)
7. Can the Tauri-Android shell prove foreground service (`dataSync` + `onTimeout`), SAF tree persistence across restarts, NSD registration, and Doze behaviour on real devices — on at least two OEMs? If any of these block, evaluate a native Kotlin shell that shares only the Rust engine.
