# DropIt Roadmap

> Where we started, where we are, where we're going. Last updated: 2026-12-31.

## What we're building

DropIt is peer-to-peer file sharing for **Windows, Linux, Android, and the
web** with one shared UI: any type, any size, any number of files, device to
device, with **nothing stored on a server**.

- **Browser ↔ anything:** WebRTC DataChannel, 16 KiB chunks with backpressure
  (streamed, never loaded into RAM), paired via room codes through a thin
  WebSocket signalling server that only relays SDP/ICE and never sees file
  names or contents.
- **App ↔ app (LAN):** the Rust core streams over TCP with per-chunk CRC-32C
  and a whole-file BLAKE3 check, resumable at the last flushed offset.
- **One UI everywhere:** the website frontend is Rust compiled to WebAssembly
  (no hand-written JS); the same bundle runs inside the Tauri 2 shell on
  desktop and Android.

### The stack

| Layer | Where | Lang |
|---|---|---|
| Transfer engine, manifest, hashing, LAN transport | `crates/core` | Rust |
| Wire framing, CRC runtime dispatch | `native/c` | C |
| CRC-32C hot kernels (SSE4.2 / ARMv8) | `native/asm` | Assembly |
| PeerConnection wrapper behind a C ABI | `native/cpp` | C++ |
| Signalling server + static site host | `crates/signaling` | Rust (Axum) |
| Website / app UI (compiled to WASM) | `crates/web` | Rust |
| Desktop + Android shell | `apps/tauri` | Rust (Tauri 2) |
| LAN CLI (`send` / `recv` / `bench`) | `apps/cli` | Rust |

## Where we started → how we got here

1. **Foundations** — Cargo workspace; C wire framing + CRC-32C runtime
   dispatch; x86_64 and aarch64 assembly CRC kernels; C++ peer ABI (loopback
   backend); core transfer engine + manifest; signalling server; first web UI
   in plain JavaScript.
2. **Architecture pivot** — migrated the website frontend from JavaScript to
   **Rust → WebAssembly** (`ecfac1e`): zero hand-written JS, one UI for web
   and app.
3. **App shell** — Tauri 2 scaffold for Windows/Linux/Android; fixed asset
   loading so the desktop app opens; Linux release bundles enabled.
4. **UX** — Quick Share–style receive prompt with cancel and search;
   responsive layout for phone, tablet, desktop; Apple-inspired radar UI with
   orbiting device avatars.
5. **Security** — OS-CSPRNG pairing codes; manifest-anchored integrity;
   receiver rejects data that contradicts the manifest.
6. **Performance & resilience** — chunk-level resume from `<dir>/.dropit/`
   state, streamed hashing (no upfront full-folder hash), live progress,
   ~250 MiB/s loopback bench.
7. **Rename** — PairDrop → DropIt everywhere: crate/package names, CLI
   binary, env vars (`DROPIT_*`), resume state dir (`.dropit/`), native
   header (`dropit.h`), UI strings, and docs. Wire magic and `pd_*` ABI
   symbols kept as opaque protocol tags.

## Where we stand now (2026-12-31)

**Phase 1: complete and committed.** Every README Phase-1 box is checked:
core + C/asm/C++ tested, signalling server, browser↔browser WebRTC transfer
(files and folders, any size), radar UI, CLI LAN transfer, resume + live
progress, Tauri scaffold.

**Phase 0: complete.** Signalling-server hardening landed and the
deadlock it carried is fixed — room-code validation, per-IP join rate
limiting, room/peer caps, idle-room expiry, 4/4 integration tests green
(`284ca4a`).

**Rename: complete.** PairDrop → DropIt across crates, binaries, env vars,
state dir, native header, UI, and docs (`1ea6dff`); web bundle rebuilt as
`dropit_web.*`.

**Phase 2 (in progress): accept-prompt + pause/cancel landed.** Native LAN
receive is wired end-to-end — core cancel flag → Tauri commands/events →
shared WASM UI panel — with resume-on-reconnect. Next up: mDNS discovery,
QUIC transport, libdatachannel.

**Test status:** core 13/13 ✅ · signalling 4/4 ✅ · cli 0 (no tests yet) ·
tauri app `cargo check` clean · web wasm builds warning-free.

**Repo state:** `main` in sync with `origin/main`
(github.com/AnkarIIT/DropIt) — 8 commits pushed on 2026-12-31.

## The road ahead

### Phase 0 — land the hardening ✅ *(done)*

- [x] Fix the `peers_json` deadlock; get all 4 signalling tests green.
- [x] Commit + push the hardening; sync `origin/main`.
- [ ] (Suggested) CI: `cargo test --workspace`, WASM build, clippy on push.

### Phase 2 — discovery, transports, transfer control *(in progress)*

- [x] **Pause/cancel + accept prompt:** core `recv_stream_with_cancel` stops
      a transfer mid-flight and keeps resume state; the Tauri shell exposes
      `start_receive` / `respond_receive` / `cancel_receive` / `stop_receive`
      with offer/progress/done events; the shared UI grows a native LAN
      panel (Listen/Stop) that reuses the accept/decline sheet, live
      progress ring, and cancel. Follow-up: native *send* from the UI
      (folder picker via the dialog plugin).
- [ ] **mDNS discovery:** zero-config "devices on this network" in the radar
      UI — no more typing codes/IPs on a LAN.
- [ ] **QUIC transport:** `quinn`-based native transport (multiplexed streams,
      built-in TLS) alongside raw TCP; keep CRC-32C + BLAKE3 as app-level
      integrity.
- [ ] **Native WebRTC:** real libdatachannel backend behind the existing C++
      ABI (`PD_WITH_LIBDATACHANNEL=1`), replacing the loopback stub →
      app↔browser direct connections.

### Phase 3 — cross-internet & distribution

- [ ] **TURN relay:** cross-NAT / cross-internet rooms (coturn + client
      config).
- [ ] **Fingerprint pairing:** short-auth-string comparison for MITM
      protection on top of the OS-RNG codes.
- [ ] **Android:** foreground-service notification for long transfers;
      MediaStore / scoped-storage receive; APK/AAB builds.
- [ ] **Windows:** code signing (SmartScreen), NSIS/MSI bundles.
- [ ] **Packaging/signing pipeline** + release automation.

### Later / ideas

- Text & clipboard transfer, transfer history, i18n, more themes.
