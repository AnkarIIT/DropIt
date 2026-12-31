use std::cell::Cell;
use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

fn usage() -> ! {
    eprintln!(
        "DropIt CLI (development transport)\n\n\
         send/recv use plain TCP without encryption or peer authentication\n\
         and are gated behind --insecure-dev. bench is loopback-only.\n\n\
         Usage:\n\
         \x20 dropit send --insecure-dev <ip:port> <file-or-dir...>\n\
         \x20 dropit recv --insecure-dev <port> <output-dir>\n\
         \x20 dropit bench [mib]\n\n\
         Example:\n\
         \x20 dropit recv --insecure-dev 53317 ~/Downloads/dropit\n\
         \x20 dropit send --insecure-dev 192.168.1.5:53317 photo.jpg folder/"
    );
    std::process::exit(2);
}

/// The TCP path is plaintext and unauthenticated (ROADMAP Stage 0): refuse
/// to run it unless the caller explicitly opts in for local development.
fn refuse_plaintext() -> ! {
    eprintln!(
        "error: the CLI transport is plain TCP — no encryption, no peer \
         authentication (development only).\nPass --insecure-dev to use it \
         for local development; the secure session protocol lands in Stage 1."
    );
    std::process::exit(2);
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let insecure = all.iter().any(|a| a == "--insecure-dev");
    let args: Vec<String> = all.into_iter().filter(|a| a != "--insecure-dev").collect();
    match args.first().map(|s| s.as_str()) {
        Some("send") if args.len() >= 3 => {
            if !insecure {
                refuse_plaintext();
            }
            let addr = &args[1];
            let inputs: Vec<PathBuf> = args[2..].iter().map(PathBuf::from).collect();
            eprintln!("connecting to {addr} ...");
            let mut stream = TcpStream::connect(addr)?;
            let start = Instant::now();
            let last_ms = Cell::new(0u128);
            let report = dropit_core::send_stream_with_progress(&mut stream, &inputs, &|p| {
                let ms = start.elapsed().as_millis();
                if ms.saturating_sub(last_ms.get()) >= 100 || p.bytes >= p.total {
                    last_ms.set(ms);
                    let secs = ms as f64 / 1000.0;
                    let speed = if secs > 0.0 {
                        p.bytes as f64 / (1024.0 * 1024.0) / secs
                    } else {
                        0.0
                    };
                    let pct = if p.total > 0 {
                        (p.bytes as f64 / p.total as f64 * 100.0) as u64
                    } else {
                        100
                    };
                    eprint!(
                        "\r sending {}/{} files · {}% · {:.0} MiB/s ",
                        p.file + 1,
                        p.files,
                        pct,
                        speed
                    );
                }
            })?;
            eprintln!();
            println!("sent {} file(s), {} byte(s)", report.files, report.bytes);
            Ok(())
        }
        Some("recv") if args.len() == 3 => {
            if !insecure {
                refuse_plaintext();
            }
            let port: u16 = args[1].parse()?;
            let out_dir = PathBuf::from(&args[2]);
            std::fs::create_dir_all(&out_dir)?;
            let listener = TcpListener::bind(("0.0.0.0", port))?;
            eprintln!("listening on port {port}, waiting for a sender ...");
            let (mut stream, peer) = listener.accept()?;
            eprintln!("connection from {peer}");
            let start = Instant::now();
            let last_ms = Cell::new(0u128);
            let report = dropit_core::recv_stream_with_progress(
                &mut stream,
                &out_dir,
                &|manifest| {
                    println!(
                        "incoming: {} file(s), {} byte(s) -> {}",
                        manifest.files.len(),
                        manifest.total_bytes(),
                        out_dir.display()
                    );
                    true // Phase 1 CLI auto-accepts; interactive prompt comes with the GUI.
                },
                &|p| {
                    let ms = start.elapsed().as_millis();
                    if ms.saturating_sub(last_ms.get()) >= 100 || p.bytes >= p.total {
                        last_ms.set(ms);
                        let secs = ms as f64 / 1000.0;
                        let speed = if secs > 0.0 {
                            p.bytes as f64 / (1024.0 * 1024.0) / secs
                        } else {
                            0.0
                        };
                        let pct = if p.total > 0 {
                            (p.bytes as f64 / p.total as f64 * 100.0) as u64
                        } else {
                            100
                        };
                        eprint!(
                            "\r receiving {}/{} files · {}% · {:.0} MiB/s ",
                            p.files_done, p.files_total, pct, speed
                        );
                    }
                },
            )?;
            eprintln!();
            println!(
                "received {} file(s), {} byte(s) into {}",
                report.files,
                report.bytes,
                out_dir.display()
            );
            Ok(())
        }
        Some("bench") => {
            let mb: u64 = match args.get(1) {
                Some(s) => s.parse()?,
                None => 64,
            };
            let dir = std::env::temp_dir().join(format!("dropit-bench-{}", std::process::id()));
            assert!(
                dir.starts_with(std::env::temp_dir()),
                "bench dir must live under the temp dir"
            );
            std::fs::create_dir_all(dir.join("src"))?;
            std::fs::create_dir_all(dir.join("dst"))?;
            let blob = dir.join("src/blob.bin");
            {
                let file = std::fs::File::create(&blob)?;
                let mut w = std::io::BufWriter::new(file);
                let mut block = vec![0u8; 1024 * 1024];
                let mut state = 0x1234_5678_9abc_def0u64;
                for byte in block.iter_mut() {
                    state = state
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    *byte = (state >> 33) as u8;
                }
                for _ in 0..mb {
                    w.write_all(&block)?;
                }
                w.flush()?;
            }
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let addr = listener.local_addr()?;
            let recv_dir = dir.join("dst");
            let handle = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                dropit_core::recv_stream(&mut stream, &recv_dir, &|_| true).unwrap();
            });
            let mut stream = TcpStream::connect(addr)?;
            let start = Instant::now();
            let report = dropit_core::send_stream(&mut stream, &[blob])?;
            let secs = start.elapsed().as_secs_f64();
            handle.join().unwrap();
            println!(
                "bench: {} MiB in {:.2}s -> {:.0} MiB/s ({:.0} MB/s)",
                report.bytes / (1024 * 1024),
                secs,
                report.bytes as f64 / (1024.0 * 1024.0) / secs,
                report.bytes as f64 / 1e6 / secs
            );
            std::fs::remove_dir_all(&dir)?;
            Ok(())
        }
        _ => usage(),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
