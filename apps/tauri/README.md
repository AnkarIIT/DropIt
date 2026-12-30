# PairDrop app (Tauri 2)

Windows / Linux / Android app. The UI is the Rust-to-WASM frontend in
`crates/web` (built into `crates/web/dist` by the `beforeBuildCommand`
in `tauri.conf.json`; requires the `wasm32-unknown-unknown` target and
`wasm-bindgen` on PATH). Native transfer lives in `pairdrop-core`.
Android builds still generate a Kotlin/Gradle shim via `tauri android`
— tool-generated glue, not hand-written app code.

This crate is intentionally **excluded from the root Cargo workspace** so
the core, CLI and signalling server build anywhere (CI, servers) without
GUI system libraries. Build the app on a desktop with:

## Linux (e.g. Fedora)

```sh
sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file \
  libsoup3-devel librsvg2-devel
cargo install tauri-cli --version '^2'
cargo tauri dev
cargo tauri build        # AppImage / .deb / .rpm bundles
```

## Windows

Install the Microsoft C++ Build Tools and WebView2, then:

```powershell
cargo install tauri-cli --version '^2'
cargo tauri dev
cargo tauri build        # .msi / .exe (NSIS)
```

## Android

Requires the Android SDK + NDK (`ANDROID_HOME` / `ANDROID_NDK_HOME`), the
Rust Android targets, and a JDK. The Assembly CRC kernel ships an
`aarch64` variant for `arm64-v8a` devices.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo tauri android init
cargo tauri android dev
cargo tauri android build --apk
```

Notes for later phases: Android needs a foreground-service notification
for long transfers (scoped storage means receiving goes through the
system file picker / MediaStore), and Windows needs code signing to
avoid SmartScreen warnings.
