#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! PairDrop Tauri shell.
//!
//! The window loads the same Rust-WASM UI as the website (crates/web/dist),
//! keeping desktop, Android and browser behaviour identical. Native transfer
//! runs in pairdrop-core (Rust + C framing + Assembly CRC); the LAN TCP
//! transport is exposed here behind a single `recv_once` command as the
//! Phase 2 starting point.

use std::path::PathBuf;
use std::sync::Mutex;

struct AppState {
    _device_name: String,
    last_report: Mutex<Option<String>>,
}

#[tauri::command]
fn device_info(state: tauri::State<'_, AppState>) -> String {
    format!(
        "{} (crc32c assembly: {})",
        state._device_name,
        pairdrop_core::ffi::crc32c_uses_assembly()
    )
}

#[tauri::command]
async fn recv_once(port: u16, out_dir: String) -> Result<String, String> {
    // Blocking LAN receive happens off the async runtime thread.
    tauri::async_runtime::spawn_blocking(move || {
        let listener = std::net::TcpListener::bind(("0.0.0.0", port)).map_err(|e| e.to_string())?;
        let (mut stream, _) = listener.accept().map_err(|e| e.to_string())?;
        let report = pairdrop_core::recv_stream(&mut stream, &PathBuf::from(&out_dir), &|_| true)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "received {} file(s), {} byte(s)",
            report.files, report.bytes
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            _device_name: pairdrop_core::device_name(),
            last_report: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![device_info, recv_once])
        .run(tauri::generate_context!())
        .expect("error while running PairDrop");
}
