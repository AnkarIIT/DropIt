# PairDrop

Send files of any type, any size, and any number of files at once —
device-to-device, with nothing stored on a server.

Targets: **Windows, Linux, Android, and the web** (one shared UI).

## How it works

- **Website (browser ↔ anything):** open the site, join a room with a
  code/link, pick a device, drop files. Transfer runs over a WebRTC
  DataChannel in 16 KiB chunks with backpressure, so huge files are
  streamed, never loaded into RAM.
- **Native apps (app ↔ app, same network):** the Rust core streams over
  TCP today (`pairdrop` CLI below), with a per-chunk CRC-32C and a
  whole-file BLAKE3 check. mDNS discovery and QUIC are Phase 2.
- **Signalling server:** WebSocket rooms + presence + SDP/ICE relay only.
  It also serves the static website. It never sees file names or contents.

Both sides must stay online for a transfer (peer-to-peer only).

## Languages — who does what

| Language | Role |
|---|---|
| **Rust** | `crates/core` (transfer engine, manifest, hashing, LAN transport), `crates/signaling` (Axum server), Tauri backend, CLI |
| **C** | `native/c/framing.c` wire framing; `native/c/crc32c.c` runtime dispatch between Assembly and portable fallback |
| **C++** | `native/cpp/webrtc_peer.cpp` PeerConnection wrapper behind a C ABI (loopback backend in Phase 1; real libdatachannel backend with `PD_WITH_LIBDATACHANNEL=1`) |
| **Assembly** | `native/asm/crc32c_x86_64.s` (SSE4.2 `crc32`) and `crc32c_aarch64.s` (ARMv8 `crc32b`) hot kernels, selected at runtime with a portable fallback |

The website UI is plain HTML/CSS/JS (browser requirement); the same UI
runs inside the Tauri app on desktop/Android (see `apps/tauri/README.md`).

## Run it

```sh
cargo test --workspace          # core (C/Assembly/C++ FFI + TCP), signalling
cargo run -p pairdrop-signaling # website + signalling on http://127.0.0.1:8080
```

Open the site in two browsers (or two tabs), join the same room code,
and send files between them.

LAN transfer with the native CLI (no server needed):

```sh
# receiver:
cargo run -p pairdrop-cli -- recv 53317 ~/Downloads/pairdrop
# sender (on the other device):
cargo run -p pairdrop-cli -- send 192.168.1.5:53317 photo.jpg some-folder/
```

## Status (Phase 1)

- [x] Rust core + C framing + Assembly CRC-32C + C++ peer ABI, all tested
- [x] Signalling server with rooms/presence/relay + embedded website
- [x] Browser ↔ browser WebRTC transfer (files and folders, any size via streaming)
- [x] Apple-inspired radar UI: orbiting device avatars, light/dark themes, spring animations, tap-to-share, search-to-filter, progress ring on the center avatar
- [x] Native CLI LAN transfer (multiple files/folders, BLAKE3-verified)
- [x] Tauri 2 desktop/Android scaffold (needs `cargo tauri` + platform SDKs; see `apps/tauri/README.md`)
- [ ] Phase 2: mDNS discovery, QUIC transport, native WebRTC (libdatachannel), pause/resume, accept prompt UI
- [ ] Phase 3: TURN relay for cross-internet, fingerprint pairing, packaging/signing
