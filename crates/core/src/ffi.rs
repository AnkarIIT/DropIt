//! Raw FFI bindings to the native layer declared in native/include/dropit.h
//! (C framing + CRC dispatch, Assembly kernels, C++ peer session).

#![allow(non_camel_case_types)]

use std::os::raw::{c_char, c_int, c_void};

pub const PD_FRAME_HEADER_LEN: usize = 21;
pub const MAGIC: [u8; 4] = [b'P', b'D', 1, 0];

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PdHeader {
    pub typ: u8,
    pub transfer_id: u32,
    pub seq: u32,
    pub payload_len: u32,
    pub crc: u32,
}

pub type PdOnMessage = Option<extern "C" fn(*mut c_void, *const u8, usize)>;
pub type PdOnState = Option<extern "C" fn(*mut c_void, c_int)>;

extern "C" {
    fn pd_frame_encode_header(
        header: *const PdHeader,
        out: *mut u8,
        out_cap: usize,
        out_len: *mut usize,
    ) -> c_int;
    fn pd_frame_decode_header(input: *const u8, len: usize, out: *mut PdHeader) -> c_int;
    fn pd_crc32c(data: *const u8, len: usize, crc: u32) -> u32;
    fn pd_crc32c_uses_assembly() -> c_int;

    fn pd_peer_create(loopback: c_int) -> *mut c_void;
    fn pd_peer_destroy(peer: *mut c_void);
    fn pd_peer_set_callbacks(
        peer: *mut c_void,
        on_message: PdOnMessage,
        on_state: PdOnState,
        user: *mut c_void,
    );
    fn pd_peer_link_loopback(a: *mut c_void, b: *mut c_void) -> c_int;
    fn pd_peer_send(peer: *mut c_void, data: *const u8, len: usize) -> c_int;
    fn pd_peer_state(peer: *mut c_void) -> c_int;
    fn pd_peer_backend_name(peer: *mut c_void) -> *const c_char;
}

pub fn crc32c(data: &[u8]) -> u32 {
    // SAFETY: data pointer/len are valid for the call duration.
    unsafe { pd_crc32c(data.as_ptr(), data.len(), 0) }
}

pub fn crc32c_chained(parts: &[&[u8]]) -> u32 {
    let mut crc = 0u32;
    for part in parts {
        // SAFETY: part pointer/len are valid for the call duration.
        crc = unsafe { pd_crc32c(part.as_ptr(), part.len(), crc) };
    }
    crc
}

pub fn crc32c_uses_assembly() -> bool {
    unsafe { pd_crc32c_uses_assembly() != 0 }
}

pub fn encode_header(header: &PdHeader) -> Result<[u8; PD_FRAME_HEADER_LEN], String> {
    let mut buf = [0u8; PD_FRAME_HEADER_LEN];
    let mut out_len = 0usize;
    // SAFETY: header/out/out_len all point to valid storage of the right size.
    let rc = unsafe { pd_frame_encode_header(header, buf.as_mut_ptr(), buf.len(), &mut out_len) };
    if rc != 0 || out_len != PD_FRAME_HEADER_LEN {
        return Err(format!("pd_frame_encode_header failed: {rc}"));
    }
    Ok(buf)
}

pub fn decode_header(bytes: &[u8]) -> Result<PdHeader, String> {
    let mut header = PdHeader::default();
    // SAFETY: bytes/out point to valid storage covered by the length argument.
    let rc = unsafe { pd_frame_decode_header(bytes.as_ptr(), bytes.len(), &mut header) };
    if rc != 0 {
        return Err(format!("pd_frame_decode_header failed: {rc}"));
    }
    Ok(header)
}

/// Round-trip one message through two linked C++ loopback peers.
/// Proves the Rust <-> C++ ABI end-to-end (callbacks included).
pub fn native_peer_loopback_roundtrip(message: &[u8]) -> Result<Vec<u8>, String> {
    struct Collector {
        received: Vec<u8>,
        states: Vec<i32>,
    }
    extern "C" fn on_message(user: *mut c_void, data: *const u8, len: usize) {
        // SAFETY: user is the Collector registered below, alive during send.
        let collector = unsafe { &mut *(user as *mut Collector) };
        // SAFETY: data/len come from the C++ peer's send call.
        collector
            .received
            .extend_from_slice(unsafe { std::slice::from_raw_parts(data, len) });
    }
    extern "C" fn on_state(user: *mut c_void, state: c_int) {
        // SAFETY: same contract as on_message.
        let collector = unsafe { &mut *(user as *mut Collector) };
        collector.states.push(state);
    }

    let mut collector = Collector {
        received: Vec::new(),
        states: Vec::new(),
    };
    let user = &mut collector as *mut Collector as *mut c_void;

    // SAFETY: opaque pointers are only passed back to the C++ ABI; both are
    // destroyed before they go out of scope.
    unsafe {
        let a = pd_peer_create(1);
        let b = pd_peer_create(1);
        if a.is_null() || b.is_null() {
            return Err("pd_peer_create returned null".into());
        }
        pd_peer_set_callbacks(b, Some(on_message), Some(on_state), user);
        if pd_peer_link_loopback(a, b) != 0 {
            pd_peer_destroy(a);
            pd_peer_destroy(b);
            return Err("pd_peer_link_loopback failed".into());
        }
        let backend = pd_peer_backend_name(a);
        let backend = if backend.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(backend)
                .to_string_lossy()
                .into_owned()
        };
        let rc = pd_peer_send(a, message.as_ptr(), message.len());
        let state = pd_peer_state(b);
        pd_peer_destroy(b);
        pd_peer_destroy(a);
        if rc != 0 {
            return Err(format!("pd_peer_send failed: {rc} (backend: {backend})"));
        }
        if state != 2 {
            return Err(format!("peer B state is {state}, expected OPEN (2)"));
        }
    }
    Ok(collector.received)
}
