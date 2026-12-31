use crate::ffi::{crc32c, decode_header, encode_header, PdHeader};
use crate::manifest::{collect_files, sanitize_relpath, FileEntry, Manifest, HASH_CHUNK};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

pub const F_MANIFEST: u8 = 1;
pub const F_FILE_START: u8 = 2;
pub const F_CHUNK: u8 = 3;
pub const F_FILE_END: u8 = 4;
pub const F_END: u8 = 5;
pub const F_RESPONSE: u8 = 6;
pub const F_CANCEL: u8 = 7;

/// Flush the receiver's resume state to disk at least this often, so an
/// interrupted transfer loses at most this much progress.
const STATE_FLUSH_BYTES: u64 = 1024 * 1024;
/// Directory inside the receive folder that holds resume state.
pub const STATE_DIR: &str = ".dropit";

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
    /// Bytes already received for this file in an earlier session; 0 on a
    /// fresh start. The receiver must agree with its own saved progress.
    offset: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileEnd {
    index: usize,
    blake3: String,
}

/// ACCEPT/REJECT reply. `resume` tells the sender where to pick up a
/// previously interrupted transfer (file index + byte offset).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct AcceptReply {
    verdict: String,
    #[serde(default)]
    resume: Option<ResumePoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ResumePoint {
    file: usize,
    offset: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ResumeState {
    id: String,
    files: Vec<FileProgress>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileProgress {
    path: String,
    size: u64,
    received: u64,
}

/// Sender-side progress snapshot for UIs.
#[derive(Clone, Copy, Debug)]
pub struct SendProgress {
    pub file: usize,
    pub files: usize,
    pub file_bytes: u64,
    pub file_total: u64,
    /// Bytes transferred so far, including resumed progress from earlier
    /// attempts, out of `total`.
    pub bytes: u64,
    pub total: u64,
}

/// Receiver-side progress snapshot for UIs.
#[derive(Clone, Copy, Debug)]
pub struct RecvProgress {
    pub files_done: usize,
    pub files_total: usize,
    pub bytes: u64,
    pub total: u64,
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

/// Deterministic transfer id derived from the input list (relative paths,
/// sizes, mtimes): the same selection gets the same id, so a rerun after a
/// dropped connection is recognised as the same transfer by the receiver.
pub fn transfer_id_for(inputs: &[PathBuf]) -> Result<u32> {
    let collected = collect_files(inputs)?;
    Ok(derive_transfer_id(&collected))
}

fn derive_transfer_id(entries: &[(PathBuf, FileEntry)]) -> u32 {
    let mut hasher = blake3::Hasher::new();
    for (disk, entry) in entries {
        hasher.update(entry.path.as_bytes());
        hasher.update(&entry.size.to_le_bytes());
        if let Ok(modified) = std::fs::metadata(disk).and_then(|m| m.modified()) {
            if let Ok(d) = modified.duration_since(UNIX_EPOCH) {
                hasher.update(&d.as_secs().to_le_bytes());
            }
        }
    }
    let digest = hasher.finalize();
    u32::from_le_bytes(digest.as_bytes()[..4].try_into().expect("4 bytes"))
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
    send_stream_with_progress(stream, inputs, &|_| {})
}

/// Like `send_stream`, but reports progress (per file and total) to `progress`
/// while chunks are pipelined out. Hashing happens on the fly as chunks are
/// read, so there is no upfront full-folder hashing delay before the first
/// byte moves.
pub fn send_stream_with_progress<S: Read + Write>(
    stream: &mut S,
    inputs: &[PathBuf],
    progress: &dyn Fn(&SendProgress),
) -> Result<TransferReport> {
    let collected = collect_files(inputs)?;
    let transfer_id = derive_transfer_id(&collected);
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

    // Wait for accept; the reply may carry a resume point from an
    // interrupted earlier attempt with the same manifest.
    let (resp, payload) = read_frame(stream)?;
    if resp.typ == F_CANCEL {
        return Err(err("receiver cancelled the transfer"));
    }
    if resp.typ != F_RESPONSE {
        return Err(err(format!(
            "expected RESPONSE, got frame type {}",
            resp.typ
        )));
    }
    let reply: AcceptReply = serde_json::from_slice(&payload)?;
    if reply.verdict != "ACCEPT" {
        return Err(err(format!(
            "receiver rejected the transfer ({:?})",
            reply.verdict
        )));
    }
    let resume = reply.resume;
    let already: u64 = match &resume {
        Some(rp) => {
            manifest
                .files
                .iter()
                .take(rp.file)
                .map(|f| f.size)
                .sum::<u64>()
                + rp.offset
        }
        None => 0,
    };

    let mut seq = 1u32;
    let mut sent_this_session: u64 = 0;
    let mut buf = vec![0u8; HASH_CHUNK];
    for (index, (disk_path, entry)) in collected.iter().enumerate() {
        let mut offset: u64 = 0;
        if let Some(rp) = &resume {
            if index < rp.file {
                continue; // fully received in an earlier session
            }
            if index == rp.file {
                offset = rp.offset; // continue inside the partial file
            }
        }
        write_frame(
            stream,
            F_FILE_START,
            transfer_id,
            seq,
            serde_json::to_string(&FileStart {
                index,
                name: entry.path.clone(),
                size: entry.size,
                offset,
            })?
            .as_bytes(),
        )?;
        seq += 1;

        let mut file = File::open(disk_path)?;
        let mut hasher = blake3::Hasher::new();
        // Hash the prefix the receiver already has so the final digest still
        // covers the whole file; the read loop below then continues at offset.
        let mut remaining = offset;
        while remaining > 0 {
            let want = buf.len().min(remaining as usize);
            let n = file.read(&mut buf[..want])?;
            if n == 0 {
                return Err(err(format!(
                    "file shrank since the manifest was built: {}",
                    entry.path
                )));
            }
            hasher.update(&buf[..n]);
            remaining -= n as u64;
        }

        let mut file_bytes = offset;
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            write_frame(stream, F_CHUNK, transfer_id, seq, &buf[..n])?;
            seq += 1;
            hasher.update(&buf[..n]);
            file_bytes += n as u64;
            sent_this_session += n as u64;
            progress(&SendProgress {
                file: index,
                files: collected.len(),
                file_bytes,
                file_total: entry.size,
                bytes: already + sent_this_session,
                total,
            });
        }
        if file_bytes != entry.size {
            return Err(err(format!(
                "file changed size during transfer: {}",
                entry.path
            )));
        }
        write_frame(
            stream,
            F_FILE_END,
            transfer_id,
            seq,
            serde_json::to_string(&FileEnd {
                index,
                blake3: hasher.finalize().to_hex().to_string(),
            })?
            .as_bytes(),
        )?;
        seq += 1;
    }

    write_frame(stream, F_END, transfer_id, seq, b"")?;

    let (resp, payload) = read_frame(stream)?;
    if resp.typ == F_CANCEL {
        return Err(err("receiver cancelled the transfer"));
    }
    if resp.typ != F_RESPONSE {
        return Err(err(format!("expected final RESPONSE, got {}", resp.typ)));
    }
    let verdict = String::from_utf8_lossy(&payload).into_owned();
    if verdict != "OK" {
        return Err(err(format!(
            "receiver did not verify the transfer ({verdict:?})"
        )));
    }
    Ok(TransferReport {
        files: manifest.files.len(),
        bytes: total,
    })
}

/// Receive one transfer over a connected stream into `out_dir`.
/// `accept` decides (after seeing the manifest) whether to receive.
pub fn recv_stream<S: Read + Write>(
    stream: &mut S,
    out_dir: &Path,
    accept: &dyn Fn(&Manifest) -> bool,
) -> Result<TransferReport> {
    recv_stream_with_progress(stream, out_dir, accept, &|_| {})
}

/// Like `recv_stream`, but reports progress to `progress`. If an earlier
/// attempt with the same manifest was interrupted, resume state under
/// `<out_dir>/.dropit/` is honoured: completed files are skipped, the
/// partial file continues at its saved offset, and the reply tells the
/// sender where to pick up.
pub fn recv_stream_with_progress<S: Read + Write>(
    stream: &mut S,
    out_dir: &Path,
    accept: &dyn Fn(&Manifest) -> bool,
    progress: &dyn Fn(&RecvProgress),
) -> Result<TransferReport> {
    recv_stream_inner(stream, out_dir, accept, progress, &AtomicBool::new(false))
}

/// Like [`recv_stream_with_progress`], but checks `cancel` between frames so
/// a GUI can stop a transfer mid-flight. A cancelled transfer keeps its
/// resume state under `<out_dir>/.dropit/`: receiving the same transfer
/// again picks up where it stopped. Call [`discard_partial_transfer`] to
/// throw the partial data away instead.
pub fn recv_stream_with_cancel<S: Read + Write>(
    stream: &mut S,
    out_dir: &Path,
    accept: &dyn Fn(&Manifest) -> bool,
    progress: &dyn Fn(&RecvProgress),
    cancel: &AtomicBool,
) -> Result<TransferReport> {
    recv_stream_inner(stream, out_dir, accept, progress, cancel)
}

fn recv_stream_inner<S: Read + Write>(
    stream: &mut S,
    out_dir: &Path,
    accept: &dyn Fn(&Manifest) -> bool,
    progress: &dyn Fn(&RecvProgress),
    cancel: &AtomicBool,
) -> Result<TransferReport> {
    let (header, payload) = read_frame(stream)?;
    if header.typ != F_MANIFEST {
        return Err(err(format!(
            "expected MANIFEST, got frame type {}",
            header.typ
        )));
    }
    let transfer_id = header.transfer_id;
    let manifest: Manifest = serde_json::from_slice(&payload)?;
    // Validate every path before accepting anything.
    for entry in &manifest.files {
        sanitize_relpath(&entry.path)?;
    }

    let state_dir = out_dir.join(STATE_DIR);
    let state_path = state_dir.join(format!("{transfer_id:08x}.json"));
    let saved: Option<ResumeState> = std::fs::read(&state_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|state: &ResumeState| {
            state.id == manifest.id
                && state.files.len() == manifest.files.len()
                && state
                    .files
                    .iter()
                    .zip(&manifest.files)
                    .all(|(saved, entry)| saved.path == entry.path && saved.size == entry.size)
        });

    // First file that is not fully received: everything before it is done.
    let resume: Option<ResumePoint> = saved.as_ref().and_then(|state| {
        state
            .files
            .iter()
            .enumerate()
            .find(|(_, fp)| fp.received < fp.size)
            .map(|(i, fp)| ResumePoint {
                file: i,
                offset: fp.received,
            })
    });
    let pre_done: usize = resume.as_ref().map(|rp| rp.file).unwrap_or(0);

    if !accept(&manifest) {
        let reply = AcceptReply {
            verdict: "REJECT".into(),
            resume: None,
        };
        write_frame(
            stream,
            F_RESPONSE,
            transfer_id,
            0,
            serde_json::to_string(&reply)?.as_bytes(),
        )?;
        return Err(err("rejected by user"));
    }
    let reply = AcceptReply {
        verdict: "ACCEPT".into(),
        resume: resume.clone(),
    };
    write_frame(
        stream,
        F_RESPONSE,
        transfer_id,
        0,
        serde_json::to_string(&reply)?.as_bytes(),
    )?;

    std::fs::create_dir_all(out_dir)?;
    std::fs::create_dir_all(&state_dir)?;
    let mut files_progress: Vec<FileProgress> = match &saved {
        Some(state) => state.files.clone(),
        None => manifest
            .files
            .iter()
            .map(|e| FileProgress {
                path: e.path.clone(),
                size: e.size,
                received: 0,
            })
            .collect(),
    };

    let total = manifest.total_bytes();
    let mut writer: Option<File> = None;
    let mut hasher = blake3::Hasher::new();
    let mut report = TransferReport {
        files: pre_done,
        bytes: 0,
    };
    let mut failed_files: Vec<String> = Vec::new();
    let mut cur_index: Option<usize> = None;
    let mut since_flush: u64 = 0;

    macro_rules! report_progress {
        () => {
            progress(&RecvProgress {
                files_done: report.files,
                files_total: manifest.files.len(),
                bytes: report.bytes,
                total,
            })
        };
    }

    loop {
        if cancel.load(Ordering::Relaxed) {
            // Keep the resume state so a later attempt can pick up here.
            return Err(err("transfer cancelled"));
        }
        let (frame, payload) = read_frame(stream)?;
        match frame.typ {
            F_FILE_START => {
                let start: FileStart = serde_json::from_slice(&payload)?;
                let entry: &FileEntry = manifest
                    .files
                    .get(start.index)
                    .ok_or_else(|| err(format!("bad file index {}", start.index)))?;
                let expected = files_progress
                    .get(start.index)
                    .map(|fp| fp.received)
                    .unwrap_or(0);
                if start.offset != expected {
                    return Err(err(format!(
                        "resume mismatch for {}: sender at {}, receiver at {}",
                        entry.path, start.offset, expected
                    )));
                }
                let dest = out_dir.join(sanitize_relpath(&entry.path)?);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                hasher = blake3::Hasher::new();
                if start.offset > 0 {
                    // Re-hash the prefix already on disk so the final digest
                    // covers the whole file; the handle ends up at offset.
                    let mut file = OpenOptions::new().read(true).write(true).open(&dest)?;
                    let mut remaining = start.offset;
                    let mut prefix = vec![0u8; HASH_CHUNK];
                    while remaining > 0 {
                        let want = prefix.len().min(remaining as usize);
                        let n = file.read(&mut prefix[..want])?;
                        if n == 0 {
                            return Err(err(format!(
                                "saved progress exceeds file on disk: {}",
                                entry.path
                            )));
                        }
                        hasher.update(&prefix[..n]);
                        remaining -= n as u64;
                    }
                    writer = Some(file);
                } else {
                    writer = Some(File::create(&dest)?);
                }
                cur_index = Some(start.index);
                let _ = start.size;
            }
            F_CHUNK => {
                let file = writer
                    .as_mut()
                    .ok_or_else(|| err("CHUNK before FILE_START"))?;
                file.write_all(&payload)?;
                hasher.update(&payload);
                report.bytes += payload.len() as u64;
                since_flush += payload.len() as u64;
                if let Some(index) = cur_index {
                    if let Some(fp) = files_progress.get_mut(index) {
                        fp.received += payload.len() as u64;
                    }
                }
                if since_flush >= STATE_FLUSH_BYTES {
                    flush_state(&state_path, &manifest.id, &files_progress)?;
                    since_flush = 0;
                }
                report_progress!();
            }
            F_FILE_END => {
                let end: FileEnd = serde_json::from_slice(&payload)?;
                let digest = hasher.finalize().to_hex().to_string();
                let index = cur_index
                    .take()
                    .ok_or_else(|| err("FILE_END before FILE_START"))?;
                writer = None; // drop the handle: userspace buffers flushed
                               // The stream's verdict must match what the sender claimed in
                               // this frame AND (when the manifest carries a pre-commitment)
                               // what the manifest promised.
                let manifest_hash = manifest
                    .files
                    .get(index)
                    .map(|e| e.blake3.as_str())
                    .unwrap_or_default();
                let path = manifest
                    .files
                    .get(index)
                    .map(|e| e.path.clone())
                    .unwrap_or_else(|| format!("index {index}"));
                if digest != end.blake3 || (!manifest_hash.is_empty() && digest != manifest_hash) {
                    failed_files.push(path.clone());
                    // Corrupt data must never land on disk; reset progress so
                    // a retry re-receives this file from the start.
                    let dest = out_dir.join(sanitize_relpath(&path)?);
                    let _ = std::fs::remove_file(&dest);
                    if let Some(fp) = files_progress.get_mut(index) {
                        fp.received = 0;
                    }
                    flush_state(&state_path, &manifest.id, &files_progress)?;
                } else {
                    report.files += 1;
                    if let Some(fp) = files_progress.get_mut(index) {
                        fp.received = fp.size;
                    }
                    flush_state(&state_path, &manifest.id, &files_progress)?;
                    since_flush = 0;
                }
                report_progress!();
            }
            F_END => {
                if failed_files.is_empty() {
                    let _ = std::fs::remove_file(&state_path);
                }
                break;
            }
            F_CANCEL => {
                return Err(err("sender cancelled the transfer"));
            }
            other => return Err(err(format!("unexpected frame type {other}"))),
        }
    }

    let verdict: &[u8] = if failed_files.is_empty() {
        b"OK"
    } else {
        b"FAIL"
    };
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

fn flush_state(state_path: &Path, id: &str, files: &[FileProgress]) -> Result<()> {
    let state = ResumeState {
        id: id.to_string(),
        files: files.to_vec(),
    };
    let tmp = state_path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(&state)?)?;
    std::fs::rename(&tmp, state_path)?;
    Ok(())
}

/// Delete partial files and resume state left behind by an interrupted
/// transfer. GUIs call this when the user explicitly cancels a receive.
pub fn discard_partial_transfer(out_dir: &Path, manifest: &Manifest) -> Result<()> {
    for entry in &manifest.files {
        let rel = match sanitize_relpath(&entry.path) {
            Ok(p) => p,
            Err(_) => continue,
        };
        let dest = out_dir.join(rel);
        if let Ok(meta) = std::fs::metadata(&dest) {
            if meta.is_file() {
                let _ = std::fs::remove_file(&dest);
            }
        }
    }
    // State files are keyed by transfer id; the id is not recoverable from a
    // bare manifest, so clear every state file (receivers handle one at a
    // time in practice).
    let state_dir = out_dir.join(STATE_DIR);
    if let Ok(entries) = std::fs::read_dir(&state_dir) {
        for e in entries.flatten() {
            if e.path().extension().map(|x| x == "json").unwrap_or(false) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dropit-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fill(path: &Path, len: usize, seed: u8) -> Vec<u8> {
        let data: Vec<u8> = (0..len)
            .map(|i| (i as u64).wrapping_mul(seed as u64 | 1) as u8)
            .collect();
        std::fs::write(path, &data).unwrap();
        data
    }

    #[test]
    fn tcp_transfer_multiple_files_including_empty_and_nested() {
        let root = tempdir("case");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(src.join("hello.txt"), b"hello dropit").unwrap();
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
            assert_eq!(report.bytes, b"hello dropit".len() as u64 + 300_000);
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        let report = recv_stream(&mut stream, &dst, &|_| true).unwrap();
        server.join().unwrap();
        assert_eq!(report.files, 3);

        assert_eq!(
            std::fs::read(dst.join("src/hello.txt")).unwrap(),
            b"hello dropit"
        );
        assert_eq!(std::fs::read(dst.join("src/empty.bin")).unwrap(), b"");
        assert_eq!(std::fs::read(dst.join("src/sub/dir/big.bin")).unwrap(), big);
        // A completed transfer leaves no resume state behind.
        assert!(!dst.join(STATE_DIR).join("state").exists());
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
            let reply: AcceptReply = serde_json::from_slice(&payload).unwrap();
            assert_eq!(reply.verdict, "ACCEPT");
            write_frame(
                &mut stream,
                F_FILE_START,
                tid,
                1,
                serde_json::to_string(&FileStart {
                    index: 0,
                    name: "f.txt".into(),
                    size: 15,
                    offset: 0,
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
                serde_json::to_string(&FileEnd {
                    index: 0,
                    blake3: claimed,
                })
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
        assert!(!dst.join("f.txt").exists(), "corrupt file was kept on disk");
    }

    #[test]
    fn sender_reports_clean_error_when_receiver_cancels() {
        let root = tempdir("cancel");
        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("x.txt"), b"payload").unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // Cancel immediately, but keep the socket open (read the manifest
            // that is in flight) so the sender can actually receive the frame;
            // dropping with unread data would RST and discard it.
            write_frame(&mut stream, F_CANCEL, 0, 0, b"").unwrap();
            let _ = read_frame(&mut stream);
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        let result = send_stream(&mut stream, std::slice::from_ref(&src));
        server.join().unwrap();
        let msg = result.unwrap_err().to_string();
        assert!(
            msg.contains("cancelled"),
            "expected a clean cancel error, got: {msg}"
        );
    }

    #[test]
    fn receiver_cancel_mid_transfer_keeps_resume_state() {
        let root = tempdir("midcancel");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();

        let mib = 1024 * 1024;
        let expected = fill(&src.join("big.bin"), 3 * mib, 13);
        let inputs = vec![src.clone()];
        let id = transfer_id_for(&inputs).unwrap();

        // ---- Session 1: receiver cancels once the first MiB has landed.
        let cancel = AtomicBool::new(false);
        let listener1 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr1 = listener1.local_addr().unwrap();
        let inputs1 = inputs.clone();
        let server1 = thread::spawn(move || {
            let (mut stream, _) = listener1.accept().unwrap();
            send_stream(&mut stream, &inputs1)
        });

        let mut stream1 = TcpStream::connect(addr1).unwrap();
        let recv_result = recv_stream_with_cancel(
            &mut stream1,
            &dst,
            &|_| true,
            &|p: &RecvProgress| {
                if p.bytes >= mib as u64 {
                    cancel.store(true, Ordering::Relaxed);
                }
            },
            &cancel,
        );
        // Closing our side unblocks the sender so it can observe the cancel.
        drop(stream1);
        let send_result = server1.join().unwrap();

        let msg = recv_result.unwrap_err().to_string();
        assert!(msg.contains("cancelled"), "receiver cancel error: {msg}");
        assert!(
            send_result.is_err(),
            "sender must notice the cancelled receiver"
        );

        // The cancel must keep resumable state at the 1 MiB flush cadence.
        let state_path = dst.join(STATE_DIR).join(format!("{id:08x}.json"));
        let saved: ResumeState =
            serde_json::from_slice(&std::fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(saved.files[0].received, mib as u64);

        // ---- Session 2: resending the same selection resumes and completes.
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let inputs2 = inputs.clone();
        let server2 = thread::spawn(move || {
            let (mut stream, _) = listener2.accept().unwrap();
            let report = send_stream(&mut stream, &inputs2).unwrap();
            assert_eq!(report.files, 1);
        });
        let mut stream2 = TcpStream::connect(addr2).unwrap();
        let report = recv_stream(&mut stream2, &dst, &|_| true).unwrap();
        server2.join().unwrap();
        assert_eq!(report.files, 1);
        assert_eq!(std::fs::read(dst.join("src/big.bin")).unwrap(), expected);
        assert!(
            !state_path.exists(),
            "state cleaned up after successful resume"
        );
    }

    #[test]
    fn interrupted_transfer_resumes_from_saved_progress() {
        let root = tempdir("resume");
        let src = root.join("src");
        let dst = root.join("dst");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&dst).unwrap();

        let mib = 1024 * 1024;
        let a = fill(&src.join("a.bin"), mib, 7); // 1 MiB: completes in session 1
        let b = fill(&src.join("b.bin"), 3 * mib, 11); // 3 MiB: dies half-way
        let a_expected = a.clone();
        let b_expected = b.clone();
        let inputs = vec![src.clone()];
        let id = transfer_id_for(&inputs).unwrap();

        // ---- Session 1: manual sender sends file 0 fully and half of file 1.
        let collected = crate::manifest::collect_files(&inputs).unwrap();
        let manifest = Manifest {
            id: id.to_string(),
            files: collected
                .into_iter()
                .map(|(_, mut e)| {
                    e.blake3 = String::new(); // lazy hashing, like send_stream
                    e
                })
                .collect(),
        };

        let listener1 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr1 = listener1.local_addr().unwrap();
        let server1 = thread::spawn(move || {
            let (mut stream, _) = listener1.accept().unwrap();
            let tid = id;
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
            let reply: AcceptReply = serde_json::from_slice(&payload).unwrap();
            assert_eq!(reply.verdict, "ACCEPT");
            assert!(reply.resume.is_none());

            let mut seq = 1u32;
            write_frame(
                &mut stream,
                F_FILE_START,
                tid,
                seq,
                serde_json::to_string(&FileStart {
                    index: 0,
                    name: "src/a.bin".into(),
                    size: a.len() as u64,
                    offset: 0,
                })
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
            seq += 1;
            for chunk in a.chunks(HASH_CHUNK) {
                write_frame(&mut stream, F_CHUNK, tid, seq, chunk).unwrap();
                seq += 1;
            }
            write_frame(
                &mut stream,
                F_FILE_END,
                tid,
                seq,
                serde_json::to_string(&FileEnd {
                    index: 0,
                    blake3: blake3::hash(&a).to_hex().to_string(),
                })
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
            seq += 1;
            write_frame(
                &mut stream,
                F_FILE_START,
                tid,
                seq,
                serde_json::to_string(&FileStart {
                    index: 1,
                    name: "src/b.bin".into(),
                    size: b.len() as u64,
                    offset: 0,
                })
                .unwrap()
                .as_bytes(),
            )
            .unwrap();
            seq += 1;
            // 1.5 MiB = 6 chunks, enough to pass the 1 MiB state-flush cadence.
            for chunk in b[..(3 * mib / 2)].chunks(HASH_CHUNK) {
                write_frame(&mut stream, F_CHUNK, tid, seq, chunk).unwrap();
                seq += 1;
            }
            // Drop the connection mid-file (simulated crash).
            drop(stream);
        });

        let s1 = TcpStream::connect(addr1).unwrap();
        let result = recv_stream(&mut { s1 }, &dst, &|_| true);
        server1.join().unwrap();
        // The interrupted session must fail, but keep resumable state.
        assert!(
            result.is_err(),
            "session 1 should end with a connection error"
        );
        let state = std::fs::read(dst.join(STATE_DIR).join(format!("{id:08x}.json"))).unwrap();
        let saved: ResumeState = serde_json::from_slice(&state).unwrap();
        assert_eq!(
            saved.files[0].received,
            a_expected.len() as u64,
            "file 0 complete"
        );
        assert_eq!(
            saved.files[1].received, mib as u64,
            "file 1 partial progress persisted at the 1 MiB flush cadence"
        );

        // ---- Session 2: the real sender picks up where session 1 died.
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let inputs2 = inputs.clone();
        let server2 = thread::spawn(move || {
            let (mut stream, _) = listener2.accept().unwrap();
            let report = send_stream(&mut stream, &inputs2).unwrap();
            assert_eq!(report.files, 2);
        });

        let mut stream2 = TcpStream::connect(addr2).unwrap();
        let report = recv_stream(&mut stream2, &dst, &|_| true).unwrap();
        server2.join().unwrap();
        assert_eq!(report.files, 2, "both files verified after resume");
        assert_eq!(std::fs::read(dst.join("src/a.bin")).unwrap(), a_expected);
        assert_eq!(std::fs::read(dst.join("src/b.bin")).unwrap(), b_expected);
        assert!(
            !dst.join(STATE_DIR).join(format!("{id:08x}.json")).exists(),
            "resume state must be cleaned up after success"
        );
    }
}
