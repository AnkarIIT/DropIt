#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! DropIt Tauri shell.
//!
//! The window loads the same Rust-WASM UI as the website (crates/web/dist),
//! keeping desktop, Android and browser behaviour identical. Native LAN
//! transfer runs in dropit-core (Rust + C framing + Assembly CRC) and is
//! exposed to the UI as Tauri commands and events:
//!
//! - `start_receive`   listens for a sender and emits `dropit://receive-offer`
//!                     with the manifest summary, then waits for the verdict;
//! - `respond_receive` delivers the user's Accept/Decline decision;
//! - `cancel_receive`  stops a running transfer mid-flight (resume state is
//!                     kept, so receiving again continues where it stopped);
//! - `stop_receive`    ends the listening session.
//!
//! Progress is streamed as `dropit://receive-progress` events, and every
//! session ends with `dropit://receive-done`.

use std::io::ErrorKind;
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::Emitter;

/// One listening/receive session, shared between commands and the worker.
struct Session {
    cancel: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    decision: Sender<bool>,
}

#[derive(Clone)]
struct AppState {
    device_name: String,
    session: Arc<Mutex<Option<Session>>>,
}

#[tauri::command]
fn device_info(state: tauri::State<'_, AppState>) -> String {
    format!(
        "{} (crc32c assembly: {})",
        state.device_name,
        dropit_core::ffi::crc32c_uses_assembly()
    )
}

/// Default receive folder: ~/Downloads/DropIt.
fn default_out_dir() -> Result<PathBuf, String> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .map_err(|_| "cannot determine the home directory".to_string())?;
    Ok(PathBuf::from(home).join("Downloads").join("DropIt"))
}

#[tauri::command]
fn start_receive(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    port: u16,
    out_dir: String,
) -> Result<String, String> {
    let mut session = state.session.lock().map_err(|e| e.to_string())?;
    if session.is_some() {
        return Err("a receive session is already active".to_string());
    }
    let out_dir = if out_dir.trim().is_empty() {
        default_out_dir()?
    } else {
        PathBuf::from(out_dir)
    };
    let listener = TcpListener::bind(("0.0.0.0", port))
        .map_err(|e| format!("cannot listen on port {port}: {e}"))?;
    // Polling accept lets `stop_receive` end the session without a second
    // connection; a blocking accept cannot be interrupted portably.
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("cannot set non-blocking mode: {e}"))?;
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let (decision_tx, decision_rx) = mpsc::channel::<bool>();
    *session = Some(Session {
        cancel: cancel.clone(),
        stop: stop.clone(),
        decision: decision_tx,
    });
    drop(session);

    let listening = format!(
        "Listening on port {port}; files land in {}",
        out_dir.display()
    );
    let app2 = app.clone();
    let state2 = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        run_receive(app2, state2, listener, out_dir, cancel, stop, decision_rx);
    });
    Ok(listening)
}

#[tauri::command]
fn respond_receive(state: tauri::State<'_, AppState>, accept: bool) -> Result<(), String> {
    let session = state.session.lock().map_err(|e| e.to_string())?;
    match session.as_ref() {
        Some(s) => s
            .decision
            .send(accept)
            .map_err(|_| "the receiver is no longer waiting".to_string()),
        None => Err("no incoming transfer to respond to".to_string()),
    }
}

#[tauri::command]
fn cancel_receive(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let session = state.session.lock().map_err(|e| e.to_string())?;
    match session.as_ref() {
        Some(s) => {
            s.cancel.store(true, Ordering::Relaxed);
            Ok(())
        }
        None => Err("no active receive to cancel".to_string()),
    }
}

#[tauri::command]
fn stop_receive(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let session = state.session.lock().map_err(|e| e.to_string())?;
    match session.as_ref() {
        Some(s) => {
            s.stop.store(true, Ordering::Relaxed);
            // If a transfer is running, stopping the session stops it too
            // (resume state is kept).
            s.cancel.store(true, Ordering::Relaxed);
            Ok(())
        }
        None => Err("no active receive session".to_string()),
    }
}

/// Block until the user answers the offer prompt (or the session is
/// cancelled/stopped). Polls so the flags are honoured while waiting.
fn wait_decision(rx: &Receiver<bool>, cancel: &AtomicBool, stop: &AtomicBool) -> bool {
    loop {
        if cancel.load(Ordering::Relaxed) || stop.load(Ordering::Relaxed) {
            return false;
        }
        match rx.try_recv() {
            Ok(accept) => return accept && !cancel.load(Ordering::Relaxed),
            Err(TryRecvError::Disconnected) => return false,
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn clear_session(state: &AppState) {
    if let Ok(mut s) = state.session.lock() {
        *s = None;
    }
}

fn run_receive(
    app: tauri::AppHandle,
    state: AppState,
    listener: TcpListener,
    out_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    decision_rx: Receiver<bool>,
) {
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            clear_session(&state);
            return;
        }
        match listener.accept() {
            Ok((mut stream, peer)) => {
                let _ = app.emit("dropit://receive-connected", peer.to_string());
                let last = Mutex::new(Instant::now());
                break dropit_core::recv_stream_with_cancel(
                    &mut stream,
                    &out_dir,
                    &|manifest| {
                        let files: Vec<serde_json::Value> = manifest
                            .files
                            .iter()
                            .map(|f| serde_json::json!({ "name": f.path, "size": f.size }))
                            .collect();
                        let _ = app.emit(
                            "dropit://receive-offer",
                            serde_json::json!({
                                "files": files,
                                "count": manifest.files.len(),
                                "total": manifest.total_bytes(),
                            }),
                        );
                        wait_decision(&decision_rx, &cancel, &stop)
                    },
                    &|p: &dropit_core::RecvProgress| {
                        let mut last = last.lock().unwrap();
                        if last.elapsed().as_millis() >= 200 || p.bytes >= p.total {
                            *last = Instant::now();
                            let _ = app.emit(
                                "dropit://receive-progress",
                                serde_json::json!({
                                    "bytes": p.bytes,
                                    "total": p.total,
                                    "filesDone": p.files_done,
                                    "filesTotal": p.files_total,
                                }),
                            );
                        }
                    },
                    &cancel,
                );
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                let _ = app.emit(
                    "dropit://receive-done",
                    serde_json::json!({
                        "ok": false, "cancelled": false, "declined": false,
                        "message": format!("connection error: {e}"),
                    }),
                );
                clear_session(&state);
                return;
            }
        }
    };
    match result {
        Ok(r) => {
            let _ = app.emit(
                "dropit://receive-done",
                serde_json::json!({
                    "ok": true, "cancelled": false, "declined": false,
                    "message": format!("Received {} file(s), {} byte(s)", r.files, r.bytes),
                    "files": r.files, "bytes": r.bytes,
                }),
            );
        }
        Err(e) => {
            let msg = e.to_string();
            let cancelled = msg.contains("cancelled");
            let declined = msg.contains("reject") || msg.contains("Declined");
            let _ = app.emit(
                "dropit://receive-done",
                serde_json::json!({
                    "ok": false, "cancelled": cancelled, "declined": declined,
                    "message": msg,
                }),
            );
        }
    }
    clear_session(&state);
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            device_name: dropit_core::device_name(),
            session: Arc::new(Mutex::new(None)),
        })
        .invoke_handler(tauri::generate_handler![
            device_info,
            start_receive,
            respond_receive,
            cancel_receive,
            stop_receive
        ])
        .run(tauri::generate_context!())
        .expect("error while running DropIt");
}
