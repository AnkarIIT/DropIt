//! Copies the static shell (index.html, style.css) into dist/ on every
//! build, next to the wasm-bindgen output. The signalling server serves
//! the same source files via include_str!, and the Tauri app embeds the
//! whole dist directory — index.html must exist there or the window
//! shows "asset not found: index.html".

use std::path::PathBuf;

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let dist = dir.join("dist");
    std::fs::create_dir_all(&dist).expect("create dist dir");
    for name in ["index.html", "style.css"] {
        let src = dir.join(name);
        std::fs::copy(&src, dist.join(name)).expect("copy static file into dist");
        println!("cargo:rerun-if-changed={}", src.display());
    }
}
