//! Disk-backed receive sink: stages incoming file data in the browser's
//! Origin Private File System (OPFS) instead of assembling it in memory,
//! verifies each file with streaming BLAKE3, and hands out disk-backed
//! download URLs.
//!
//! OPFS is reached through dynamic JS interop (`js_sys::Reflect`) because
//! the typed web-sys bindings for the File System Access API are
//! incomplete; this matches the codebase's existing interop style.

use std::collections::{HashMap, HashSet};
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;

/// One staged file: its OPFS file handle, the open sync access handle
/// (until `flush_close`), and the streaming hash.
pub struct StagedFile {
    pub file_handle: JsValue,
    access: Option<JsValue>,
    hasher: blake3::Hasher,
}

impl StagedFile {
    /// Write `bytes` at the absolute file offset and update the hash.
    pub fn write(&mut self, offset: u64, bytes: &[u8]) -> Result<(), String> {
        let Some(access) = self.access.as_ref() else {
            return Err("staged file is closed".into());
        };
        let arr = js_sys::Uint8Array::from(bytes);
        let opts = js_sys::Object::new();
        js_sys::Reflect::set(&opts, &"at".into(), &(offset as f64).into())
            .map_err(|e| format!("write options failed: {e:?}"))?;
        let n = js_call(access, "write", &[arr.into(), opts.into()])?;
        let n = n.as_f64().unwrap_or(-1.0);
        if (n as usize) != bytes.len() {
            return Err(format!(
                "short write: {} of {} bytes",
                n as usize,
                bytes.len()
            ));
        }
        self.hasher.update(bytes);
        Ok(())
    }

    /// Flush and close the access handle; the file handle stays usable for
    /// `getFile()` downloads. The digest remains readable afterwards.
    pub fn flush_close(&mut self) -> Result<(), String> {
        if let Some(access) = self.access.take() {
            js_call(&access, "flush", &[])?;
            js_call(&access, "close", &[])?;
        }
        Ok(())
    }

    pub fn digest(&self) -> String {
        self.hasher.finalize().to_hex().to_string()
    }
}

/// All staged files for one offer session.
pub struct Sink {
    files: HashMap<String, StagedFile>,
}

impl Sink {
    /// Create the staging directory tree for one session and open every
    /// staged file. `names` are the manifest-relative paths from the offer.
    pub async fn open(session_id: &str, names: &[String]) -> Result<Sink, String> {
        if session_id.is_empty()
            || !session_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("unsafe session id".into());
        }
        let storage_root = opfs_root().await?;
        let staging = sub_dir(&storage_root, "dropit-staging").await?;
        let root = sub_dir(&staging, session_id).await?;

        let mut files = HashMap::new();
        let mut used: HashSet<String> = HashSet::new();
        for name in names {
            let components = safe_components(name)?;
            let (file_name, dirs) = components.split_last().expect("non-empty checked above");
            let dir = ensure_dirs(&root, dirs).await?;
            let dir_key = dirs.join("/");
            let staged_name = unique_name(file_name, &dir_key, &mut used);
            let staged = create_staged(&dir, &staged_name).await?;
            files.insert(name.clone(), staged);
        }
        Ok(Sink { files })
    }

    pub fn get(&self, path: &str) -> Option<&StagedFile> {
        self.files.get(path)
    }

    pub fn get_mut(&mut self, path: &str) -> Option<&mut StagedFile> {
        self.files.get_mut(path)
    }
}

/// Usage and quota in bytes (0.0 when the browser does not report them).
pub async fn storage_estimate() -> Result<(f64, f64), String> {
    let storage = navigator_storage()?;
    let p = js_call(&storage, "estimate", &[])?;
    let est = await_promise(p)
        .await
        .map_err(|e| format!("storage estimate failed: {e}"))?;
    let usage = js_sys::Reflect::get(&est, &"usage".into())
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let quota = js_sys::Reflect::get(&est, &"quota".into())
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    Ok((usage, quota))
}

/// Disk-backed object URL for a staged file handle (getFile + objectURL).
pub async fn object_url(file_handle: &JsValue) -> Result<String, String> {
    let p = js_call(file_handle, "getFile", &[])?;
    let file = await_promise(p)
        .await
        .map_err(|e| format!("getFile failed: {e}"))?;
    let file: web_sys::File = file
        .dyn_into()
        .map_err(|_| "getFile did not return a File")?;
    // File is a Blob; object URLs behave identically, and the typed Blob
    // constructor exists in every web-sys we target.
    let blob: web_sys::Blob = file.unchecked_into();
    web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|e| format!("object URL failed: {e:?}"))
}

fn navigator_storage() -> Result<JsValue, String> {
    let nav: JsValue = web_sys::window().ok_or("no window")?.navigator().into();
    let storage = js_sys::Reflect::get(&nav, &"storage".into())
        .map_err(|e| format!("navigator.storage unavailable: {e:?}"))?;
    if storage.is_undefined() || storage.is_null() {
        return Err("this browser has no OPFS support".into());
    }
    Ok(storage)
}

async fn opfs_root() -> Result<JsValue, String> {
    let storage = navigator_storage()?;
    let p = js_call(&storage, "getDirectory", &[])?;
    await_promise(p)
        .await
        .map_err(|e| format!("OPFS getDirectory failed: {e}"))
}

async fn sub_dir(parent: &JsValue, name: &str) -> Result<JsValue, String> {
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"create".into(), &true.into())
        .map_err(|e| format!("directory options failed: {e:?}"))?;
    let p = js_call(
        parent,
        "getDirectoryHandle",
        &[JsValue::from_str(name), opts.into()],
    )?;
    await_promise(p)
        .await
        .map_err(|e| format!("getDirectoryHandle({name}) failed: {e}"))
}

async fn ensure_dirs(root: &JsValue, components: &[String]) -> Result<JsValue, String> {
    let mut cur: JsValue = root.clone();
    for c in components {
        cur = sub_dir(&cur, c).await?;
    }
    Ok(cur)
}

async fn create_staged(dir: &JsValue, name: &str) -> Result<StagedFile, String> {
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"create".into(), &true.into())
        .map_err(|e| format!("file options failed: {e:?}"))?;
    let p = js_call(
        dir,
        "getFileHandle",
        &[JsValue::from_str(name), opts.into()],
    )?;
    let fh = await_promise(p)
        .await
        .map_err(|e| format!("getFileHandle({name}) failed: {e}"))?;
    let p = js_call(&fh, "createSyncAccessHandle", &[])?;
    let access = await_promise(p)
        .await
        .map_err(|e| format!("createSyncAccessHandle({name}) failed: {e}"))?;
    Ok(StagedFile {
        file_handle: fh,
        access: Some(access),
        hasher: blake3::Hasher::new(),
    })
}

/// Validate one manifest-relative path into safe directory components.
/// Mirrors the native sanitiser: no absolute paths, `..`, NUL, or
/// backslashes; bounded component and total length (PROTOCOL.md §4.2).
fn safe_components(path: &str) -> Result<Vec<String>, String> {
    if path.is_empty() || path.len() > 4096 {
        return Err(format!("unsafe path length: {path:?}"));
    }
    let mut out = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("unsafe path component in {path:?}"));
        }
        if part.contains('\\') || part.contains('\0') || part.len() > 255 {
            return Err(format!("unsafe path component in {path:?}"));
        }
        out.push(part.to_string());
    }
    if out.len() > 64 {
        return Err("too many path components".into());
    }
    Ok(out)
}

/// Collision-safe staged name within one directory: "b.txt", then
/// "b (2).txt", "b (3).txt", …  `used` holds "<dir>/<name>" keys.
fn unique_name(name: &str, dir_key: &str, used: &mut HashSet<String>) -> String {
    let first = format!("{dir_key}/{name}");
    if used.insert(first) {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut n = 2;
    loop {
        let candidate = format!("{stem} ({n}){ext}");
        if used.insert(format!("{dir_key}/{candidate}")) {
            return candidate;
        }
        n += 1;
    }
}

fn js_call(obj: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let func: js_sys::Function = js_sys::Reflect::get(obj, &JsValue::from_str(method))
        .map_err(|e| format!("{method} lookup failed: {e:?}"))?
        .dyn_into()
        .map_err(|_| format!("{method} is not callable"))?;
    let arr = js_sys::Array::new();
    for a in args {
        arr.push(a);
    }
    func.apply(&JsValue::NULL, &arr)
        .map_err(|e| format!("{method} failed: {e:?}"))
}

/// Await a JS promise value produced by the interop calls above.
async fn await_promise(v: JsValue) -> Result<JsValue, String> {
    let p: js_sys::Promise = v.dyn_into().map_err(|_| "expected a Promise")?;
    JsFuture::from(p)
        .await
        .map_err(|e| format!("promise rejected: {e:?}"))
}
