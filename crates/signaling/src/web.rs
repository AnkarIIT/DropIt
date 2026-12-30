//! Serves the PairDrop website, whose frontend is Rust compiled to
//! WebAssembly (crates/web). The HTML shell and stylesheet are generated
//! here in Rust; the .wasm and its wasm-bindgen glue are read from the
//! dist directory (PAIRDROP_WEB_DIST, default crates/web/dist), produced
//! by building crates/web for wasm32 and running wasm-bindgen.

use crate::web_css::CSS;
use axum::{
    http::{header, StatusCode},
    response::{Html, IntoResponse},
};
use std::path::PathBuf;

fn dist_dir() -> PathBuf {
    std::env::var("PAIRDROP_WEB_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("crates/web/dist"))
}

pub fn index_html() -> String {
    let mut s = String::from(
        "<!doctype html><html lang=\"en\" data-theme=\"light\"><head>\
         <meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1, viewport-fit=cover\">\
         <meta name=\"description\" content=\"PairDrop sends files directly between nearby devices, with nothing stored on a server.\">\
         <title>PairDrop: send files to nearby devices</title><style>",
    );
    s.push_str(CSS);
    s.push_str(
        "</style></head><body>\
         <script type=\"module\">import init from \"/pairdrop_web.js\";init(\"/pairdrop_web.wasm\");</script>\
         </body></html>",
    );
    s
}

pub async fn index() -> Html<String> {
    Html(index_html())
}

async fn serve_dist_file(name: &str, content_type: &str) -> impl IntoResponse {
    match std::fs::read(dist_dir().join(name)) {
        Ok(bytes) => (StatusCode::OK, [(header::CONTENT_TYPE, content_type)], bytes).into_response(),
        Err(_) => (
            StatusCode::NOT_FOUND,
            "web bundle missing: build crates/web for wasm32 and run wasm-bindgen \
             into crates/web/dist (see README)",
        )
            .into_response(),
    }
}

pub async fn wasm_js() -> impl IntoResponse {
    serve_dist_file("pairdrop_web.js", "application/javascript").await
}

pub async fn wasm_bin() -> impl IntoResponse {
    // wasm-bindgen names the module pairdrop_web_bg.wasm; we serve it at
    // the stable URL /pairdrop_web.wasm used by the generated init call.
    serve_dist_file("pairdrop_web_bg.wasm", "application/wasm").await
}
