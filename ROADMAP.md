# DropIt Roadmap

> Outcome-based plan. Last updated: 2026-12-31. This replaces the earlier feature-ordered phases; the completed foundation is preserved at the bottom.

## North star

**From an Android phone, send any regular file or folder to a Windows or Linux device, or to a few devices, and have it arrive quickly and intact without understanding networks.** The same flow should work from a browser tab without installing anything, and across the internet when a direct path is impossible.

Beta is earned when all of these are true on real devices:

- Android to Windows and Linux works offline on the same Wi-Fi, with no account and no plaintext transport.
- A phone on mobile data can send to a PC at home through a relay, with the relay unable to read file contents.
- Browser to native and native to browser work for large files without collecting the whole file in RAM.
- One selection can go to several devices; each device accepts, resumes, and fails independently.
- A 10 GB file and a many-thousand-file folder survive an interrupted Wi-Fi connection without starting over.
- A first-time user can tell which device they are sending to and can verify it with a QR scan or a matching code.

## Verified snapshot: 2026-12-31

`cargo test --workspace` passes: 13 core tests and 4 signalling tests. This covers framing, CRC vectors, the C++ loopback peer, local TCP transfer, cancel, tamper detection, resume, and signalling room limits.

Not verified yet: real Android, Windows, or Linux devices; encrypted native transport; browser-to-native transfer; TURN relay; Android background behaviour; real-device throughput; any CI workflow. The "~250 MiB/s" loopback bench is a development datapoint, not a product performance claim.

The foundation is real, but user-facing security and large-file reliability are not there yet. The gap table is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); the reasoning is in [docs/RESEARCH.md](docs/RESEARCH.md).

## Roadmap at a glance

| Stage | Outcome | Effort for one experienced full-time developer | Gate to the next stage |
|---|---|---|---|
| **0. Truth and safety gate** | The repo stops claiming things the code does not do, and plaintext transfer is no longer a user-facing path. | 0.5 to 1 week | CI green; threat model and protocol outline written; insecure CLI clearly gated |
| **1. Native LAN MVP** | Android, Windows, and Linux send files and folders to each other on the same network, encrypted and authenticated. | 4 to 6 weeks | Real-device LAN matrix, interruption tests, and pairing tests pass |
| **2. Remote and browser** | Cross-network sends via WebRTC and TURN, plus a browser client that does not hold large files in RAM. | 4 to 6 weeks | Relay path works on real networks; browser receive is disk-backed; NAT matrix passes |
| **3. Group and polish** | One-to-many sending, trusted devices, history, pause/retry, and a UI a non-technical person can use without a walkthrough. | 2 to 3 weeks | Fan-out test, usability sessions, accessibility basics |
| **4. Beta hardening and release** | Signed installers, safe public relay operation, fuzzing, external review, and supportable release process. | 3 to 4 weeks, overlaps stages 2 and 3 | No open critical or high security findings; signed builds; rollback plan |

Stage 1 is internally split: **1a** (desktop↔desktop QUIC golden path, ~2–3 weeks) lands first; **1b** (Android, ~2–4 weeks) follows and is gated on the Tauri-Android spike (RESEARCH spike 7). The 4–6 week range assumes the spike goes well; a native Kotlin fallback shell adds time.

**Planning estimate:** about 13 to 18 calendar weeks for one experienced full-time developer to reach a public beta, if stages 2 to 4 overlap as shown. Part-time work is roughly two to three times longer. App-store review and external audit scheduling are outside this estimate. These are estimates to be revised after the spikes in [RESEARCH.md](docs/RESEARCH.md), not delivery promises.

**Current sequencing: website first (decided 2026-12-31).** The browser path gets the next working sessions because it is zero-install, testable in two tabs, and its engine work is reused by every later stage. The stage labels below stay as capability gates; execution order is:

1. **W1 — disk-backed browser receive:** OPFS staging, streaming BLAKE3 verification, quota check, collision-safe publish. Fixes the two honesty-breaking gaps (RAM assembly, no digest check).
2. **W2 — session protocol v0.1 over WebRTC:** typed messages, versioning, limits, first-contact code comparison.
3. **W3 — browser resume:** receiver-issued resume token + OPFS journal.
4. **W4 — signalling productionization:** message caps, TLS runbook, TURN credentials endpoint.
5. **W5 — TURN end-to-end:** coturn deployment + real cross-network matrix on real networks.
6. **W6 — website UX polish:** folders in the received list, per-file progress, error states, accessibility basics.

The native app (Stage 1) follows once the engine is stable, with the Tauri-Android spike (RESEARCH spike 7) still gating Android work.

## Stage 0: Truth and safety gate

**Why first:** the current docs say files are never loaded into RAM and native transfer is "Phase 2", while the browser receiver keeps parts in memory and the native LAN transport is plain TCP with auto-accept. Shipping that as "secure" would be worse than shipping less.

- Correct README and roadmap claims before adding features.
- Review and adopt the threat model and session protocol outline in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); the byte-level draft now lives in [docs/PROTOCOL.md](docs/PROTOCOL.md) (v0.1). Firm up identity binding, resume tokens, versioning, and limits now; keep the frame layout a versioned draft refined alongside the first implementation. Decide the QUIC stream layout (recommendation: control stream plus one stream per file). Time-box the spec work; it must not become a writing project. Collect test vectors as the spec stabilises.
- Mark the CLI TCP path as a development transport. Remove auto-accept from any user-facing build. Prefer an explicit `--insecure-dev` flag if the CLI must remain for testing.
- Add CI: formatting, workspace tests, signalling tests, Wasm build, and desktop builds where runners allow. Fail on warnings that matter.
- Add property and fuzz tests for frame decoding, manifest pages, and path sanitising (deterministic in-repo guards first; cargo-fuzz targets when CI can run them).
- Time-box the two riskiest unknowns: libdatachannel builds on the three target platforms, and Android mDNS/multicast behaviour.

**Exit:** CI runs on every push; no user-facing docs imply that plaintext TCP is safe or that browser receive streams to disk; the next protocol change has a written spec; a developer can explain the trust model in one minute.

## Stage 1: Native LAN MVP

**Outcome:** the first path worth showing someone. Open DropIt on two desktops on the same Wi-Fi, tap the peer, confirm with a QR scan or matching code, choose files, accept, and watch them arrive over QUIC. No account, no internet, no port forwarding. Stage 1 is split so the desktop golden path lands first and Android follows its own gate.

**1a — desktop golden path:**

- **Protocol and core:** versioned session protocol from the [draft spec](docs/PROTOCOL.md); random 128-bit session ID; metadata-first paged manifest (`transfer_id_for` stops hashing whole trees); streaming file reads and writes; per-file BLAKE3 at end of file; bounded in-flight window; durable checkpoints in the app data store; cancel and reconnect.
- **Native LAN transport:** QUIC with TLS 1.3, ALPN `dropit/1`, control stream plus one stream per file. Device identity keys, QR pairing, code comparison, certificate/public-key pinning, and a local trust list. Retire plain TCP from the normal UI.
- **Discovery:** mDNS for nearby native devices, plus QR and direct endpoint fallback when multicast is blocked. Show the device as unverified until the encrypted handshake confirms it. On networks that isolate clients (guest/office Wi-Fi), detect and explain instead of showing an empty radar.
- **File safety:** staging directory, atomic publish, collision-safe naming, Windows-safe name mapping, free-space check, no symlink following, no overwrites by default. Move resume state out of the user's receive folder into the app data store.
- **Desktop shells:** send and receive from the shared UI on Windows and Linux; folder picker; tray/background indicator.
- **Scope discipline:** the legacy web UI path is frozen during Stage 1 (no new features there); it migrates to the session engine over WebRTC in Stage 2.
- **Diagnostics:** opt-in crash reports and redacted structured logs from day one, to support the real-device matrix.
- **Builds:** repeatable Linux and Windows builds in CI or a documented local pipeline.

**1a exit criteria:**

- Windows ↔ Linux passes on real hardware over Wi-Fi with the WAN unplugged. Send one 10 GB file and one folder with at least 5,000 files.
- Empty files, empty directories, nested folders, Unicode and emoji names, and names that are invalid on Windows all arrive or are renamed deterministically with a clear report.
- A wrong code or changed peer key blocks the transfer. A malicious manifest with `../`, absolute paths, or symlinks is rejected or safely contained by test.
- Killing either app mid-transfer and retrying resumes from the last durable checkpoint. Existing destination files are not overwritten.
- No production UI path offers plaintext TCP. Peak memory stays flat while file size grows; record the measured number.

**1b — Android (gated on RESEARCH spike 7):**

- **Native app:** Android shell proving the Tauri-Android path from spike 7 (or the Kotlin fallback): Storage Access Framework or MediaStore receive, foreground-service notification with `onTimeout` handling, resume after the app reopens, and mDNS/NSD registration. Background behaviour tested on at least two Android vendors.
- **Builds:** repeatable Android build in CI or a documented local pipeline.

**1b exit criteria:**

- Android 12 or newer sends to Windows 11 and to at least one mainstream Linux distribution over the same Wi-Fi, internet disconnected and the router's WAN cable unplugged.
- Screen-off, lock-screen, and (best effort) Doze scenarios complete or pause with a user-visible resume; the 6-hour `dataSync` allowance is handled via `onTimeout`.
- Sharing a file from another Android app via the share sheet reaches DropIt, or the gap is documented as a later item.

**Not in this stage:** browser, NAT traversal, TURN, group send, iOS, Quick Share compatibility. Isolated-network (AP client isolation) direct transfers are detected and explained; the relayed path arrives in Stage 2.

## Stage 2: Remote and browser

**Outcome:** send to a browser with no install, and send between two networks when one or both devices are behind a home router or carrier NAT. Direct connection is preferred; TURN is the fallback.

**Build:**

- **Native WebRTC:** finish the real libdatachannel backend behind the existing C ABI, with SDP/ICE exchange over the signalling service. The same session engine must run over WebRTC without a forked implementation.
- **WebRTC channels:** reliable ordered control and data channels per peer; 16 KiB messages for browser compatibility; send-side buffered-amount handling; bounded application window.
- **Signalling service:** production TLS, strict message limits, heartbeats, room expiry, and short-lived TURN credentials. Keep room tokens out of logs. Put the room token in the URL fragment for share links.
- **First-contact verification:** code comparison bound to the DTLS transcript and identity keys, or a QR/pairing token. A room link by itself is routing, not trust.
- **TURN:** deploy coturn with quotas, relay port limits, and metrics. Try direct ICE first. Explain relayed connections honestly.
- **Browser receive:** choose a disk-backed sink per browser: File System Access API where available, OPFS staging with quota handling otherwise. Remove the in-memory `Vec<Vec<u8>>` assembly path from the large-file flow. Add BLAKE3 verification and resume where the browser permits it; otherwise state the limit clearly before accept.
- **Browser sender:** keep the existing File.slice streaming approach, add the same integrity checks and a clear failure path. Browser sending does not need to load whole files into RAM.
- **Resume across path changes:** reconnect with the same receiver-issued resume token, re-hash the staging prefix, and continue. Test a switch from Wi-Fi to mobile data.

**Exit criteria:**

- Android on mobile data sends a 2 GB file to Windows on a home network with TURN forced. The same selection tries a direct path when the network allows it. TURN logs and captures contain no file names or contents.
- Browser to native and native to browser each transfer at least 2 GB on a Chromium browser with disk-backed receive, with a verified digest. On browsers without a usable disk sink, the UI states the practical limit instead of pretending.
- Signalling sees only room membership and connection setup data in its logs and database. No file names, hashes, or chunks appear there.
- A wrong first-contact code blocks the channel. Pairing a second time with a changed peer key raises a visible warning.
- Losing the connection mid-file and reconnecting resumes without resending completed files. Signalling restart drops active rooms cleanly without corrupting local resume state.
- Load and abuse checks pass: join floods, oversized signalling messages, room flooding, and expired TURN credentials are rejected.

**Not in this stage:** QUIC over the internet, browser-side durable identity, multi-recipient fan-out.

## Stage 3: Group and polish

**Outcome:** one selection, several destinations, no mystery progress bars. This is where DropIt starts to feel smooth rather than merely functional.

**Build:**

- **Fan-out coordinator:** send one selection to several recipients. Independent accept, progress, pause, cancel, retry, and resume per recipient. Start with two concurrent recipient sessions by default.
- **Trusted devices:** opt-in auto-accept per device, rename and remove trust, and a clear re-verify flow when a key changes. Default remains "ask every time".
- **Everyday control:** pause and resume, retry failed items, open destination folder, copy path, speed and ETA, and plain-language errors for no space, no permission, blocked multicast, relay needed, and file changed during send.
- **History:** local transfer history with per-recipient result and a clear-history action. No cloud sync.
- **Interface quality:** responsive phone, tablet, and desktop layouts; keyboard and screen-reader basics; light and dark themes; English and Hindi first, with strings ready for more languages.
- **Platform fit:** share-sheet entry on Android if feasible, drag and drop on desktop, and a tray/background indicator that reflects actual transfer state.

**Exit criteria:**

- One selection to three devices, mixing native and browser. One declines, one drops mid-transfer, and one finishes. The dropped one resumes alone; the others are unaffected.
- A relayed group send shows the extra bandwidth or is capped before it starts.
- Moderated sessions with first-time users complete a LAN send and a remote send without someone explaining which button to press. Record where they hesitate and fix blocking confusion.
- Basic keyboard navigation and screen-reader labels work in the send and receive flows.

## Stage 4: Beta hardening and release

**Outcome:** a beta a cautious person can install, a service that can be operated without surprises, and evidence that the security claims hold.

**Build:**

- **Release pipeline:** signed Windows installers (NSIS and/or MSI), Linux AppImage plus deb/rpm as supported, signed Android APK and AAB, versioning, release notes, and a rollback path. Windows code signing is needed to avoid routine SmartScreen friction.
- **Update path:** signed updates with a staged rollout, or a clearly manual update path for beta. Do not ship an auto-updater without a signing key and rollback plan.
- **Security work:** independent review of the pairing and session protocol, dependency and licence audit, fuzzing on every parser, and a written threat-model check against the implementation. Fix critical and high findings before public beta.
- **Operations:** deploy signalling and TURN with TLS, monitoring, alerting, quotas, backups of configuration (not files), and a runbook for relay saturation and room floods. Publish a plain-language privacy page.
- **Quality evidence:** real-device test matrix, interruption and NAT matrix, browser storage matrix, performance report, known limitations, and troubleshooting guide. Collect crash reports only with opt-in consent.
- **Docs:** installation, first transfer, pairing, relay privacy, self-hosting, and recovery from a failed transfer.

**Exit:** signed builds install and complete first transfers on the supported OS list; no open critical or high security findings; fuzzers run clean on the agreed budget; relay cost and abuse controls are understood; support can diagnose a failed transfer from redacted diagnostics.

## Success measures

These are targets to validate, not measured results. Set the baseline on real hardware before publishing them.

| Area | Measure | Target for beta |
|---|---|---|
| LAN speed | Goodput compared with `iperf3` TCP on the same link and hardware | At least 70% of baseline, with the gap explained before release |
| Browser speed | DataChannel goodput for browser to native on the same LAN | Within 60% of the native LAN path, or document why |
| Memory | Peak memory growth while sending or receiving a 50 GB single file | Flat within fixed buffers; report measured peak |
| Resume | Data re-sent after an interruption | At most the last uncheckpointed window, not the whole file |
| First byte | Accept to first chunk for a 10 GB file | Under 2 seconds on a healthy LAN, with metadata-first manifest |
| Pairing | Steps for a first-time native LAN send | One tap, one QR scan or code check, then accept |
| Trust | Unverified or wrong-code sessions that reach file data | Zero |

## Risks and responses

| Risk | Early warning | Response |
|---|---|---|
| libdatachannel is painful to build for Android or Windows | Stage 0 spike cannot cross-compile or connect in a day or two | Try a Rust WebRTC crate behind the same transport interface; keep the session engine unchanged |
| Tauri-Android shell is unproven (foreground service, SAF, NSD, OEM Doze) | Spike 7 fails or burns more than a week | Fall back to a native Kotlin Android shell that shares only the Rust engine; the UI is then per-platform |
| Android kills or times out long transfers | Test device stops after screen-off or 6 hours of `dataSync` | Foreground service with `onTimeout`, durable checkpoints, user-visible resume; test user-initiated transfer jobs |
| TURN egress cost or abuse | Relay share rises or unknown rooms consume relay | Direct-first, short-lived credentials, quotas, small beta, self-host option |
| Browser cannot handle huge files | OPFS quota or missing directory picker on a target browser | Native app is the documented large-file path; show the browser limit before accept |
| Pairing is annoying enough that people disable security | Users ask for auto-accept on first contact | Make QR the primary flow; allow opt-in trusted devices only after verification |
| Scope expands into a platform | New features land before the first path is reliable | One golden path per stage; no sync, accounts, Quick Share, or extra transports before Stage 2 exit |
| Security flaw in a new protocol | Fuzzing, review, or a mismatch between code and spec | No custom crypto; spec plus test vectors; external review before beta; pause releases until fixed |

## Later, only after beta

- **Quick Share-compatible receive or send:** an isolated optional adapter, with licence review (open implementations are GPL-3.0 while DropIt is MIT), an OEM test matrix, and an honest experimental label.
- **iOS and macOS:** native apps or a well-tested browser path first; no AirDrop/AWDL dependency.
- **CLI parity:** scriptable send/receive that uses the same authenticated session protocol and is not an insecure back door.
- **QUIC for remote native-to-native:** only if real measurements show WebRTC is the bottleneck and ICE-over-QUIC can be maintained without duplicating too much.
- **Advanced group transport:** chunk reuse across recipients or recipient-assisted forwarding only if group sends become a common workload.
- **Checkpointed (merkle) hashing** so very large resumes skip re-hashing the received prefix.
- **Optional integrations:** OS share targets, file-manager context menus, and accessibility improvements driven by user feedback.

## Completed foundation and retired plan

The old roadmap used "Phase 0, 1, 2, 3" labels and called Phase 1 complete. That meant the feature foundation was assembled, not that the product was secure or ready for daily use. Those labels are retired so "complete" cannot be read as "shippable".

Built and committed before this plan:

- Cargo workspace with a Rust core, C framing and CRC-32C, x86_64 and aarch64 assembly kernels, and a C++ peer ABI with a loopback backend.
- Core manifest and transfer engine with multiple files and folders, per-file BLAKE3 verification, cancel, and chunk-level resume; local TCP tests pass.
- Axum signalling server with WebSocket rooms, presence, SDP/ICE relay, room-code validation, join rate limiting, room/peer caps, and idle expiry; four integration tests pass.
- Rust-to-Wasm web UI with a radar-style device view, accept prompt, file and folder picking, and browser-to-browser WebRTC transfer over one DataChannel.
- Tauri 2 desktop/Android shell loading the same UI, with native LAN receive, accept/decline, cancel, progress events, and resume.
- Native CLI with `send`, `recv`, and `bench`; PairDrop-to-DropIt rename across crates, binaries, environment variables, state directory, and docs.

The next commit should not be another feature until Stage 0 is complete. After that, protect the first golden path through Stage 1 before widening the product.
