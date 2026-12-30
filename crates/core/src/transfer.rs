use crate::ffi::{crc32c, decode_header, encode_header, PdHeader};
use crate::manifest::{collect_files, sanitize_relpath, FileEntry, Manifest, HASH_CHUNK};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub const F_MANIFEST: u8 = 1;
pub const F_FILE_START: u8 = 2;
pub const F_CHUNK: u8 = 3;
pub const F_FILE_END: u8 = 4;
pub const F_END: u8 = 5;
pub const F_RESPONSE: u8 = 6;

#[derive(Debug)]
pub struct TransferError(pub String);

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for TransferError {}
impl From<String> for TransferError {
    fn from(e: String) -> Self {
        TransferError(e)
    }
}
impl From<io::Error> for TransferError {
    fn from(e: io::Error) -> Self {
        TransferError(e.to_string())
    }
}
impl From<serde_json::Error> for TransferError {
    fn from(e: serde_json::Error) -> Self {
        TransferError(e.to_string())
    }
}
pub type Result<T> = std::result::Result<T, TransferError>;

fn err(msg: impl Into<String>) -> TransferError {
    TransferError(msg.into())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileStart {
    index: usize,
    name: String,
    size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileEnd {
    index: usize,
    blake3: String,
}

#[derive(Clone, Debug, Default)]
pub struct TransferReport {
    pub files: usize,
    pub bytes: u64,
}

pub fn random_transfer_id() -> u32 {
    let mut buf = [0u8; 4];
    getrandom::getrandom(&mut buf).expect("OS CSPRNG unavailable");
    u32::from_ne_bytes(buf)
}

pub fn write_frame<W: Write>(
    writer: &mut W,
    typ: u8,
    transfer_id: u32,
    seq: u32,
    payload: &[u8],
) -> Result<()> {
    let header = PdHeader {
        typ,
        transfer_id,
        seq,
        payload_len: payload.len() as u32,
        crc: crc32c(payload),
    };
    let bytes = encode_header(&header).map_err(err)?;
    writer.write_all(&bytes)?;
    writer.write_all(payload)?;
    writer.flush()?;
    Ok(())
}

pub fn read_frame<R: Read>(reader: &mut R) -> Result<(PdHeader, Vec<u8>)> {
    let mut head = [0u8; crate::ffi::PD_FRAME_HEADER_LEN];
    reader.read_exact(&mut head)?;
    let header = decode_header(&head).map_err(err)?;
    let mut payload = vec![0u8; header.payload_len as usize];
    reader.read_exact(&mut payload)?;
    let actual = crc32c(&payload);
    if actual != header.crc {
        return Err(err(format!(
            "chunk CRC mismatch: header {:#010x}, computed {actual:#010x}",
            header.crc
        )));
    }
    Ok((header, payload))
}

/// Send files/directories over a connected stream. Blocks until the receiver
/// accepts, the data is sent, and the receiver reports hash verification.
pub fn send_stream<S: Read + Write>(stream: &mut S, inputs: &[PathBuf]) -> Result<TransferReport> {
    let collected = collect_files(inputs)?;
    let transfer_id = random_transfer_id();
    let manifest = Manifest {
        id: transfer_id.to_string(),
        files: collected.iter().map(|(_, e)| e.clone()).collect(),
    };
    let total: u64 = manifest.total_bytes();

    write_frame(
        stream,
        F_MANIFEST,
        transfer_id,
        0,
        serde_json::to_string(&manifest)?.as_bytes(),
    )?;

    let (resp, payload) = read_frame(stream)?;
    if resp.typ != F_RESPONSE {
        return Err(err(format!("expected RESPONSE, got frame type {}", resp.typ)));
    }
    let verdict = String::from_utf8_lossy(&payload).into_owned();
    if verdict != "ACCEPT" {
        return Err(err(format!("receiver rejected the transfer ({verdict:?})")));
    }

    let mut seq = 1u32;
    let mut buf = vec![0u8; HASH_CHUNK];
    for (index, (disk_path, entry)) in collected.iter().enumerate() {
        write_frame(
            stream,
            F_FILE_START,
            transfer_id,
            seq,
            serde_json::to_string(&FileStart {
                index,
                name: entry.path.clone(),
                size: entry.size,
            })?
            .as_bytes(),
        )?;
        seq += 1;

        let mut file = File::open(disk_path)?;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            write_frame(stream, F_CHUNK, transfer_id, seq, &buf[..n])?;
            seq += 1;
        }

        write_frame(
            stream,
            F_FILE_END,
            transfer_id,
            seq,
            serde_json::to_string(&FileEnd {
                index,
                blake3: entry.blake3.clone(),
            })?
            .as_bytes(),
        )?;
        seq += 1;
    }

    write_frame(stream, F_END, transfer_id, seq, b"")?;

    let (resp, payload) = read_frame(stream)?;
    if resp.typ != F_RESPONSE {
        return Err(err(format!("expected final RESPONSE, got {}", resp.typ)));
    }
    let verdict = String::from_utf8_lossy(&payload).into_owned();
    if verdict != "OK" {
        return Err(err(format!("receiver did not verify the transfer ({verdict:?})")));
    }
    Ok(TransferReport { files: manifest.files.len(), bytes: total })
}

/// Receive one transfer over a connected stream into `out_dir`.
/// `accept` decides (after seeing the manifest) whether to receive.
pub fn recv_stream<S: Read + Write>(
    stream: &mut S,
    out_dir: &Path,
    accept: &dyn Fn(&Manifest) -> bool,
) -> Result<TransferReport> {
    let (header, payload) = read_frame(stream)?;
    if header.typ != F_MANIFEST {
        return Err(err(format!("expected MANIFEST, got frame type {}", header.typ)));
    }
    let transfer_id = header.transfer_id;
    let manifest: Manifest = serde_json::from_slice(&payload)?;
    // Validate every path before accepting anything.
    for entry in &manifest.files {
        sanitize_relpath(&entry.path)?;
    }

    if !accept(&manifest) {
        write_frame(stream, F_RESPONSE, transfer_id, 0, b"REJECT")?;
        return Err(err("rejected by user"));
    }
    write_frame(stream, F_RESPONSE, transfer_id, 0, b"ACCEPT")?;

    std::fs::create_dir_all(out_dir)?;
    let mut writer: Option<File> = None;
    let mut hasher = blake3::Hasher::new();
    let mut report = TransferReport::default();
    let mut failed_files: Vec<String> = Vec::new();
    let mut current: Option<(usize, PathBuf)> = None;

    loop {
        let (frame, payload) = read_frame(stream)?;
        match frame.typ {
            F_FILE_START => {
                let start: FileStart = serde_json::from_slice(&payload)?;
                let entry: &FileEntry = manifest
                    .files
                    .get(start.index)
                    .ok_or_else(|| err(format!("bad file index {}", start.index)))?;
                let dest = out_dir.join(sanitize_relpath(&entry.path)?);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                writer = Some(File::create(&dest)?);
                hasher = blake3::Hasher::new();
                current = Some((start.index, dest));
                let _ = start.size;
            }
            F_CHUNK => {
                let file = writer.as_mut().ok_or_else(|| err("CHUNK before FILE_START"))?;
                file.write_all(&payload)?;
                hasher.update(&payload);
                report.bytes += payload.len() as u64;
            }
            F_FILE_END => {
                let end: FileEnd = serde_json::from_slice(&payload)?;
                let digest = hasher.finalize().to_hex().to_string();
                let (index, dest) =
                    current.take().ok_or_else(|| err("FILE_END before FILE_START"))?;
                // The stream's verdict must match both what the sender claimed
                // in this frame AND what the manifest promised; either
                // disagreement is corruption or tampering.
                let manifest_hash = manifest
                    .files
                    .get(index)
                    .map(|e| e.blake3.as_str())
                    .unwrap_or_default();
                if digest != end.blake3 || digest != manifest_hash {
                    failed_files.push(
                        manifest
                            .files
                            .get(index)
                            .map(|e| e.path.clone())
                            .unwrap_or_else(|| format!("index {index}")),
                    );
                    // A file that failed verification must never land on disk.
                    let _ = std::fs::remove_file(&dest);
                } else {
                    report.files += 1;
                }
                writer = None;
            }
            F_END => break,
            other => return Err(err(format!("unexpected frame type {other}"))),
        }
    }

    let verdict: &[u8] = if failed_files.is_empty() { b"OK" } else { b"FAIL" };
    write_frame(stream, F_RESPONSE, transfer_id, u32::MAX, verdict)?;
    if !failed_files.is_empty() {
        return Err(err(format!(
            "hash verification failed for {} file(s): {}",
            failed_files.len(),
            failed_files.join(", ")
        )));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pairdrop-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tcp_transfer_multiple_files_including_empty_and_nested() {
        let root = tempdir("case");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("hello.txt"), b"hello pairdrop").unwrap();
        std::fs::write(src.join("empty.bin"), b"").unwrap();
        std::fs::create_dir_all(src.join("sub/dir")).unwrap();
        let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(src.join("sub/dir/big.bin"), &big).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let inputs = vec![src.clone()];
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let report = send_stream(&mut stream, &inputs).unwrap();
            assert_eq!(report.files, 3);
            assert_eq!(report.bytes, 14 + 300_000);
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        let report = recv_stream(&mut stream, &dst, &|_| true).unwrap();
        server.join().unwrap();
        assert_eq!(report.files, 3);

        assert_eq!(
            std::fs::read(dst.join("src/hello.txt")).unwrap(),
            b"hello pairdrop"
        );
        assert_eq!(std::fs::read(dst.join("src/empty.bin")).unwrap(), b"");
        assert_eq!(std::fs::read(dst.join("src/sub/dir/big.bin")).unwrap(), big);
    }

    #[test]
    fn receiver_rejects_data_contradicting_the_manifest() {
        let root = tempdir("adversarial");
        let dst = root.join("dst");
        std::fs::create_dir_all(&dst).unwrap();

        let real_hash = blake3::hash(b"trustworthy bytes").to_hex().to_string();
        let claimed = real_hash.clone();
        let manifest = Manifest {
            id: "adversarial".into(),
            files: vec![FileEntry {
                path: "f.txt".into(),
                size: 15,
                blake3: real_hash,
            }],
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let tid = 7;
            write_frame(
                &mut stream,
                F_MANIFEST,
                tid,
                0,
                serde_json::to_string(&manifest).unwrap().as_bytes(),
            )
            .unwrap();
            let (hdr, payload) = read_frame(&mut stream).unwrap();
            assert_eq!(hdr.typ, F_RESPONSE);
            assert_eq!(payload, b"ACCEPT");
            write_frame(
                &mut stream,
                F_FILE_START,
                tid,
                1,
                serde_json::to_string(&FileStart {
                    index: 0,
                    name: "f.txt".into(),
                    size: 15,
                })
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
            write_frame(&mut stream, F_CHUNK, tid, 2, b"corrupted bytes").unwrap();
            write_frame(
                &mut stream,
                F_FILE_END,
                tid,
                3,
                serde_json::to_string(&FileEnd { index: 0, blake3: claimed })
                    .unwrap()
                    .as_bytes(),
            )
            .unwrap();
            write_frame(&mut stream, F_END, tid, 4, b"").unwrap();
            let (hdr, payload) = read_frame(&mut stream).unwrap();
            assert_eq!(hdr.typ, F_RESPONSE);
            assert_eq!(payload, b"FAIL");
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        let result = recv_stream(&mut stream, &dst, &|_| true);
        server.join().unwrap();
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("f.txt"), "error should name the file: {msg}");
        assert!(
            !dst.join("f.txt").exists(),
            "corrupt file was kept on disk"
        );
    }
}
