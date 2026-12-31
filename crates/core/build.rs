//! Compiles the native layer (C framing, C++ peer, Assembly CRC kernels)
//! into a static library and links it into Rust.
//!
//! Compiler selection: $CC / $CXX / $AR if set, otherwise the host default
//! (`cc`/`c++`/`ar`, or clang/llvm-ar on Windows where GAS syntax needs a
//! clang driver rather than MSVC's assembler).
//! Set PD_WITH_LIBDATACHANNEL=1 to link the real libdatachannel backend.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(cmd: &mut Command, what: &str) {
    let out = cmd
        .output()
        .unwrap_or_else(|e| panic!("failed to run {what}: {e}"));
    if !out.status.success() {
        panic!(
            "{what} failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

fn collect_files(dir: &Path, acc: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read native dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, acc);
        } else {
            acc.push(path);
        }
    }
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let native = manifest_dir.join("../../native");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let target = std::env::var("TARGET").unwrap_or_default();
    let is_windows = target.contains("windows");

    let mut seen = HashSet::new();
    let mut all = Vec::new();
    collect_files(&native, &mut all);
    for f in all {
        if seen.insert(f.clone()) {
            println!("cargo:rerun-if-changed={}", f.display());
        }
    }
    println!("cargo:rerun-if-env-changed=PD_WITH_LIBDATACHANNEL");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=CXX");

    let cc = std::env::var("CC").unwrap_or_else(|_| {
        if is_windows {
            "clang".into()
        } else {
            "cc".into()
        }
    });
    let cxx = std::env::var("CXX").unwrap_or_else(|_| {
        if is_windows {
            "clang++".into()
        } else {
            "c++".into()
        }
    });
    let ar = std::env::var("AR").unwrap_or_else(|_| {
        if is_windows {
            "llvm-ar".into()
        } else {
            "ar".into()
        }
    });
    let with_libdatachannel = std::env::var("PD_WITH_LIBDATACHANNEL").is_ok_and(|v| v == "1");

    let include = native.join("include");
    let mut objects: Vec<PathBuf> = Vec::new();

    let mut c_sources = vec![native.join("c/framing.c"), native.join("c/crc32c.c")];
    if target.contains("aarch64") {
        c_sources.push(native.join("asm/crc32c_aarch64.s"));
    } else if target.contains("x86_64") || target.contains("i686") || target.contains("i386") {
        c_sources.push(native.join("asm/crc32c_x86_64.s"));
    }
    for src in &c_sources {
        let obj = out_dir.join(format!("{}.o", src.file_stem().unwrap().to_string_lossy()));
        let mut cmd = Command::new(&cc);
        cmd.arg("-O2")
            .arg("-fPIC")
            .arg("-std=c17")
            .arg("-Wall")
            .arg("-Wextra")
            .arg(format!("-I{}", include.display()))
            .arg("-c")
            .arg(src)
            .arg("-o")
            .arg(&obj);
        run(&mut cmd, &format!("compile {}", src.display()));
        objects.push(obj);
    }

    let cpp_src = native.join("cpp/webrtc_peer.cpp");
    let cpp_obj = out_dir.join("webrtc_peer.o");
    let mut cmd = Command::new(&cxx);
    cmd.arg("-O2")
        .arg("-fPIC")
        .arg("-std=c++17")
        .arg("-Wall")
        .arg("-Wextra")
        .arg(format!("-I{}", include.display()));
    if !is_windows {
        cmd.arg("-pthread");
    }
    if with_libdatachannel {
        cmd.arg("-DPD_WITH_LIBDATACHANNEL");
    }
    cmd.arg("-c").arg(&cpp_src).arg("-o").arg(&cpp_obj);
    run(&mut cmd, &format!("compile {}", cpp_src.display()));
    objects.push(cpp_obj);

    let lib = out_dir.join("libdropit_native.a");
    let _ = std::fs::remove_file(&lib);
    let mut cmd = Command::new(&ar);
    cmd.arg("rcs").arg(&lib);
    for obj in &objects {
        cmd.arg(obj);
    }
    run(&mut cmd, "archive libdropit_native.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=dropit_native");
    if with_libdatachannel {
        println!("cargo:rustc-link-lib=datachannel");
    }
    if target.contains("linux") || target.contains("android") {
        println!("cargo:rustc-link-lib=stdc++");
    } else if target.contains("apple") {
        println!("cargo:rustc-link-lib=c++");
    }
}
