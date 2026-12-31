# DropIt — Session Summary (2026-12-31 → 2027-01-01)

A working log of this development session: what was decided, what was built,
what is verified, and what comes next. Use this to resume work in a fresh
session.

## Project snapshot

**DropIt** (repo: `AnkarIIT/DropIt`, branch `main`) — P2P file sharing for
Android / Windows / Linux / browser, formerly "PairDrop" (renamed earlier).
Stack: Rust core engine (`crates/core`), Axum signalling server
(`crates/signaling`), Rust→WASM web UI (`crates/web`), Tauri 2 shell
(`apps/tauri`), CLI (`apps/cli`), native C/asm/C++ (`native/`).

Canonical docs: `docs/RESEARCH.md`, `docs/ARCHITECTURE.md`,
`docs/PROTOCOL.md`, `ROADMAP.md`, and this file. (Root duplicates of
ARCHITECTURE/RESEARCH were deleted — `docs/` is canonical.)

## Decisions made this session

1. **Website-first sequencing** — the browser path gets the next working
   sessions (zero-install, two-tab test loop, engine reused by all later
   stages). Recorded in `ROADMAP.md` as W1–W6; the native app (Stage 1)
   follows once the engine is stable. Tauri-Android spike (RESEARCH spike 7)
   still gates Android work.
2. **Plan review: approve with minor corrections** — all factual claims in
   the three docs were cross-verified against code; review feedback was
   folded into the docs (see below).
3. **Commit hygiene: one commit per file**, always pushed.

## Work completed

### 1. Plan review + doc fixes

- Verified claims against code: RAM assembly in browser receive ✓, native
  TCP plaintext + CLI auto-accept ✓, Google STUN hardcoded / no TURN ✓
  (`crates/web/src/lib.rs`), 13 core + 4 signalling tests ✓.
- **Bonus finding:** `collect_files` hashes the whole tree eagerly before
  sending (contradicts `send_stream_with_progress`'s docstring), and
  `transfer_id_for()` wastes a full-tree hash to build an unused u32.
  Recorded in the ARCHITECTURE gap table.
- Root `ARCHITECTURE.md` / `RESEARCH.md` duplicates deleted.
- Review feedback folded in: QUIC stream layout decided (control stream +
  per-file streams), AP/client-isolation threat row, SPAKE2+ (RFC 9382)
  naming fix, spec licence (CC0-1.0 / MIT), Stage 1 split into **1a**
  (desktop QUIC golden path) / **1b** (Android, spike-7 gated), web-UI
  freeze during Stage 1, opt-in diagnostics, merkle checkpointing listed
  under "later", citation-status note in RESEARCH.md.

### 2. Stage 0 (truth and safety gate)

- **`docs/PROTOCOL.md`** — session protocol draft v0.1: frame header, 17
  control messages (HELLO/HELLO_ACK/OFFER/ACCEPT/REJECT/FILE_START/CHUNK/
  FILE_END/FILE_DONE/CANCEL/ERROR/RESUME_TOKEN/...), version negotiation,
  limits (64 KiB control / 16 KiB chunk), SAS first-contact code
  comparison, receiver-issued resume token, 5 open decisions.
- **`.github/workflows/ci.yml`** — fmt (3 workspaces), clippy
  `-D warnings`, tests, wasm build + dist generation, Tauri check.
- **CLI gating** — plaintext TCP refuses to run without `--insecure-dev`
  (smoke-tested: no flag → exit 2 with explanation; flag → listens).
- **`crates/core/tests/fuzz_guards.rs`** — 5 deterministic fuzz-guard
  tests (random garbage, truncated/corrupted frames, round-trips,
  malformed JSON manifests, nasty paths).
- Clippy/rustfmt cleanup across the workspace (7 warnings fixed; 6 files
  reformatted).

### 3. W1 — disk-backed browser receive (complete, pushed `4e1d573`)

Fixes the two honesty-breaking gaps (RAM assembly, no digest check):

- **New `crates/web/src/sink.rs`:**
  - `StagedFile` — OPFS sync-access handle + streaming `blake3::Hasher`;
    `write(offset, bytes)`, `flush_close()`, `digest()`.
  - `Sink` — per-session directory tree under OPFS, collision-safe naming
    (`b (2).txt`), path sanitisation mirroring the native sanitiser.
  - `storage_estimate()` (quota check) and `object_url()` (disk-backed
    download URLs).
  - All OPFS access via `js_sys::Reflect` dynamic interop (web-sys typed
    coverage is incomplete).
- **`crates/web/src/lib.rs` rewiring:**
  - Receiver: accept → quota check → OPFS staging → chunks written
    straight to disk → `file_end` verifies claimed BLAKE3 against the
    streaming digest → flush/close → download link. Bytes arriving before
    staging is ready are queued and drained in order. Failures produce a
    clean `fail_receive` (cancel to peer + plain-language error).
  - Sender: per-file incremental BLAKE3, digest attached to `file_end`.
    Backward compatible: senders that omit the digest are accepted
    unverified (noted in the gap table).
  - Peer `cancel` unwinds the local send loop too.
- CI wasm job gained a `clippy -D warnings` step; ROADMAP W1–W6 note and
  ARCHITECTURE §11 gap row updated.

## Verified state

- wasm build ✅ · rustfmt clean (3 workspaces) ✅ · clippy `-D warnings`
  clean ✅ · workspace tests green: **22 total** (13 core + 5 fuzz guards +
  4 signalling) ✅ · `crates/web/dist` regenerated ✅ · all commits pushed,
  CI green on GitHub ✅.

## Known caveats / manual test needed

- **No browser in the dev environment** — W1 needs a manual two-tab test:
  `cargo run -p dropit-signaling`, open `http://127.0.0.1:8080` in two
  tabs, join the same room, send a large file. Check: RAM stays flat,
  digest verifies, download link works.
- Folder structure is preserved in OPFS staging, but downloads are
  per-file links (browser limitation; zip = W6).
- Resume is not implemented yet (staging persists in OPFS, so W3 has a
  foundation).

## Next steps

1. **W1 manual browser test** (above); fix anything it surfaces.
2. **W2 — session protocol v0.1 over WebRTC** (`docs/PROTOCOL.md`):
   typed control messages, version negotiation, limits, first-contact SAS
   code comparison. Both sides live in `crates/web`, so sender and receiver
   change together. Reuse `sink.rs` unchanged.
3. Then W3 (browser resume via OPFS + receiver-issued resume token),
   W4 (signalling productionization: size caps, TLS runbook, TURN
   credentials), W5 (TURN e2e on real networks), W6 (website UX polish).
4. Native app (Stage 1a/1b) after the engine is stable, gated on RESEARCH
   spike 7 (Tauri-Android proof).

## Working conventions (for future sessions)

- **One commit per file**; push after each work unit.
- Tone: concise Hinglish with the user; repo docs/commits in English.
- Gotchas hit repeatedly: `apply_patch` hunks must be in file order;
  `JsFuture::from` needs a `js_sys::Promise` (use the `await_promise`
  helper in `sink.rs`); web-sys lacks `Url::create_object_url_with_file`
  (cast File→Blob); RefMut disjoint fields need a `&mut *st` rebind;
  temporary Refs must be bound before use; use `set -o pipefail` (pipes
  mask cargo exit codes); rustfmt/clippy were installed via rustup this
  session.
- Web search API was down (402) during review — external citations in
  RESEARCH.md are flagged unverified; spot-check before publishing.