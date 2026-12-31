use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

pub const HASH_CHUNK: usize = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileEntry {
    /// Path relative to the drop root, using '/' separators.
    pub path: String,
    pub size: u64,
    pub blake3: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub files: Vec<FileEntry>,
}

impl Manifest {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// Reject absolute paths, `..`, backslash tricks and empty names so a
/// malicious sender cannot make the receiver write outside its folder.
pub fn sanitize_relpath(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.contains('\\') || rel.contains('\0') {
        return Err(format!("unsafe file path: {rel:?}"));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("absolute file path not allowed: {rel:?}"));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err(format!("unsafe file path: {rel:?}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("empty file path: {rel:?}"));
    }
    Ok(out)
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; HASH_CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

struct Collector {
    files: Vec<(PathBuf, FileEntry)>,
}

impl Collector {
    fn push_file(&mut self, disk: &Path, rel: String) -> io::Result<()> {
        let meta = std::fs::metadata(disk)?;
        if !meta.is_file() {
            return Ok(());
        }
        let hash = hash_file(disk)?;
        self.files.push((
            disk.to_path_buf(),
            FileEntry {
                path: rel,
                size: meta.len(),
                blake3: hash,
            },
        ));
        Ok(())
    }

    fn walk_dir(&mut self, dir: &Path, rel_prefix: &Path) -> io::Result<()> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        entries.sort();
        for path in entries {
            let rel = rel_prefix.join(path.file_name().unwrap_or_default());
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if path.is_dir() {
                self.walk_dir(&path, &rel)?;
            } else {
                self.push_file(&path, rel_str)?;
            }
        }
        Ok(())
    }
}

/// Collect files/directories into (disk path, manifest entry) pairs.
/// Directories keep their folder name in the relative path.
pub fn collect_files(inputs: &[PathBuf]) -> io::Result<Vec<(PathBuf, FileEntry)>> {
    let mut collector = Collector { files: Vec::new() };
    for input in inputs {
        if input.is_dir() {
            let name = input
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "files".to_string());
            collector.walk_dir(input, Path::new(&name))?;
        } else if input.is_file() {
            let name = input
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            collector.push_file(input, name)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no such file or directory: {}", input.display()),
            ));
        }
    }
    Ok(collector.files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_accepts_plain_relative_paths() {
        assert_eq!(
            sanitize_relpath("a/b.txt").unwrap(),
            PathBuf::from("a/b.txt")
        );
        assert_eq!(sanitize_relpath("./a.txt").unwrap(), PathBuf::from("a.txt"));
    }

    #[test]
    fn sanitize_rejects_escapes() {
        for bad in ["../evil.txt", "a/../../evil", "/etc/passwd", "a\\b.txt", ""] {
            assert!(sanitize_relpath(bad).is_err(), "should reject {bad:?}");
        }
    }
}
