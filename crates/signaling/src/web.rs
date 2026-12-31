//! Serves the DropIt website, whose frontend is Rust compiled to
//! WebAssembly (crates/web). The HTML shell and stylesheet are the
//! authored files in crates/web (index.html, style.css), embedded here
//! at compile time; the .wasm and its wasm-bindgen glue are read from
//! the dist directory (DROPIT_WEB_DIST, default crates/web/dist),
//! produced by building crates/web for wasm32 and running wasm-bindgen
//! (its build.rs also copies index.html/style.css into dist for Tauri).

use axum::{
    http::{header, StatusCode},
    response::{Html, IntoResponse},
};
use std::path::PathBuf;

fn dist_dir() -> PathBuf {
    std::env::var("DROPIT_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("crates/web/dist"))
}

const INDEX_HTML: &str = include_str!("../../web/index.html");
const STYLE_CSS: &str = include_str!("../../web/style.css");

pub async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

pub async fn style() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css")], STYLE_CSS)
}

async fn serve_dist_file(name: &str, content_type: &str) -> impl IntoResponse {
    match std::fs::read(dist_dir().join(name)) {
        Ok(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, content_type)],
            bytes,
        )
            .into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            "web bundle missing: build crates/web for wasm32 and run wasm-bindgen \
             into crates/web/dist (see README)",
        )
            .into_response(),
    }
}

pub async fn wasm_js() -> impl IntoResponse {
    serve_dist_file("dropit_web.js", "application/javascript").await
}

pub async fn wasm_bin() -> impl IntoResponse {
    // wasm-bindgen names the module dropit_web_bg.wasm; serve it under
    // its real name so the same URL resolves in Tauri's asset protocol.
    serve_dist_file("dropit_web_bg.wasm", "application/wasm").await
}
