use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!(
        "PairDrop CLI\n\n\
         Usage:\n\
         \x20 pairdrop send <ip:port> <file-or-dir...>\n\
         \x20 pairdrop recv <port> <output-dir>\n\n\
         Example:\n\
         \x20 pairdrop recv 53317 ~/Downloads/pairdrop\n\
         \x20 pairdrop send 192.168.1.5:53317 photo.jpg folder/"
    );
    std::process::exit(2);
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|s| s.as_str()) {
        Some("send") if args.len() >= 3 => {
            let addr = &args[1];
            let inputs: Vec<PathBuf> = args[2..].iter().map(PathBuf::from).collect();
            eprintln!("connecting to {addr} ...");
            let mut stream = TcpStream::connect(addr)?;
            let report = pairdrop_core::send_stream(&mut stream, &inputs)?;
            println!(
                "sent {} file(s), {} byte(s)",
                report.files, report.bytes
            );
            Ok(())
        }
        Some("recv") if args.len() == 3 => {
            let port: u16 = args[1].parse()?;
            let out_dir = PathBuf::from(&args[2]);
            std::fs::create_dir_all(&out_dir)?;
            let listener = TcpListener::bind(("0.0.0.0", port))?;
            eprintln!("listening on port {port}, waiting for a sender ...");
            let (mut stream, peer) = listener.accept()?;
            eprintln!("connection from {peer}");
            let report = pairdrop_core::recv_stream(&mut stream, &out_dir, &|manifest| {
                println!(
                    "incoming: {} file(s), {} byte(s) -> {}",
                    manifest.files.len(),
                    manifest.total_bytes(),
                    out_dir.display()
                );
                true // Phase 1 CLI auto-accepts; interactive prompt comes with the GUI.
            })?;
            println!(
                "received {} file(s), {} byte(s) into {}",
                report.files,
                report.bytes,
                out_dir.display()
            );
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
