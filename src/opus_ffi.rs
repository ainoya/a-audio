//! FFI to the in-module libopus (compiled by `build.rs` for wasm32 only) plus the
//! small C-runtime shims it needs.
//!
//! libopus is C, so when linked into `wasm32-unknown-unknown` it references a handful
//! of libc/libm symbols that the bare target does not provide. The full surface is
//! tiny — memcpy/memset come from compiler-builtins, `__stack_pointer` /
//! `__indirect_function_table` come from wasm-ld, and the only real shims are:
//!   - `malloc` / `free`  → routed to Rust's global allocator (size-prefixed).
//!   - `cos/exp/exp2/log/log10` → thin wrappers over the `libm` crate.
//! Rust's FFI references to `aa_opus_*` are what keep libopus from being dead-stripped.

use core::alloc::Layout;
use core::ffi::c_void;

use crate::error::{AudioError, Result};

// Opaque libopus state handles.
#[allow(non_camel_case_types)]
pub enum OpusDecoder {}
#[allow(non_camel_case_types)]
pub enum OpusEncoder {}

extern "C" {
    fn aa_opus_dec_create(sample_rate: i32, channels: i32) -> *mut OpusDecoder;
    fn aa_opus_dec_decode(
        dec: *mut OpusDecoder,
        data: *const u8,
        len: i32,
        pcm: *mut f32,
        frame_size: i32,
    ) -> i32;
    fn aa_opus_dec_destroy(dec: *mut OpusDecoder);

    fn aa_opus_create(sample_rate: i32, channels: i32, bitrate: i32) -> *mut OpusEncoder;
    fn aa_opus_encode(
        enc: *mut OpusEncoder,
        pcm: *const f32,
        frame_size: i32,
        out: *mut u8,
        max_out: i32,
    ) -> i32;
    fn aa_opus_destroy(enc: *mut OpusEncoder);
}

/// Max Opus frame per channel: 120 ms @ 48 kHz. Fits any single packet's output.
pub const MAX_FRAME_PER_CHANNEL: usize = 5760;

/// Safe RAII wrapper over a libopus decoder.
pub struct Decoder {
    raw: *mut OpusDecoder,
    channels: usize,
}

impl Decoder {
    pub fn new(sample_rate: u32, channels: usize) -> Result<Self> {
        let raw = unsafe { aa_opus_dec_create(sample_rate as i32, channels as i32) };
        if raw.is_null() {
            return Err(AudioError::Codec("libopus: decoder init failed".into()));
        }
        Ok(Self { raw, channels })
    }

    /// Decode one packet into interleaved f32 PCM. `out` must hold at least
    /// `MAX_FRAME_PER_CHANNEL * channels` samples. Returns samples per channel.
    pub fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Result<usize> {
        let cap = (out.len() / self.channels) as i32;
        let n = unsafe {
            aa_opus_dec_decode(
                self.raw,
                packet.as_ptr(),
                packet.len() as i32,
                out.as_mut_ptr(),
                cap,
            )
        };
        if n < 0 {
            return Err(AudioError::Codec(format!("libopus decode failed ({n})")));
        }
        Ok(n as usize)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { aa_opus_dec_destroy(self.raw) };
    }
}

/// Safe RAII wrapper over a libopus encoder.
pub struct Encoder {
    raw: *mut OpusEncoder,
}

impl Encoder {
    pub fn new(sample_rate: u32, channels: usize, bitrate: i32) -> Result<Self> {
        let raw = unsafe { aa_opus_create(sample_rate as i32, channels as i32, bitrate) };
        if raw.is_null() {
            return Err(AudioError::Codec("libopus: encoder init failed".into()));
        }
        Ok(Self { raw })
    }

    /// Encode one frame of interleaved f32 PCM (`frame_size` = samples per channel)
    /// into `out`, returning the number of compressed bytes written.
    pub fn encode(&mut self, pcm: &[f32], frame_size: usize, out: &mut [u8]) -> Result<usize> {
        let n = unsafe {
            aa_opus_encode(
                self.raw,
                pcm.as_ptr(),
                frame_size as i32,
                out.as_mut_ptr(),
                out.len() as i32,
            )
        };
        if n < 0 {
            return Err(AudioError::Codec(format!("libopus encode failed ({n})")));
        }
        Ok(n as usize)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { aa_opus_destroy(self.raw) };
    }
}

// ---------------------------------------------------------------------------
// C-runtime shims. libopus links against these; the bare wasm target has no libc.
// ---------------------------------------------------------------------------

/// Bytes reserved before each allocation to remember its total size for `free`.
/// 16 keeps the returned payload 16-byte aligned (libopus's worst-case alignment).
const HEADER: usize = 16;

#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    if size == 0 {
        return core::ptr::null_mut();
    }
    let total = HEADER + size;
    let layout = match Layout::from_size_align(total, HEADER) {
        Ok(l) => l,
        Err(_) => return core::ptr::null_mut(),
    };
    let base = std::alloc::alloc(layout);
    if base.is_null() {
        return core::ptr::null_mut();
    }
    (base as *mut usize).write(total);
    base.add(HEADER) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn free(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    let base = (ptr as *mut u8).sub(HEADER);
    let total = (base as *mut usize).read();
    let layout = Layout::from_size_align_unchecked(total, HEADER);
    std::alloc::dealloc(base, layout);
}

#[no_mangle]
pub extern "C" fn cos(x: f64) -> f64 {
    libm::cos(x)
}

#[no_mangle]
pub extern "C" fn exp(x: f64) -> f64 {
    libm::exp(x)
}

#[no_mangle]
pub extern "C" fn exp2(x: f64) -> f64 {
    libm::exp2(x)
}

#[no_mangle]
pub extern "C" fn log(x: f64) -> f64 {
    libm::log(x)
}

#[no_mangle]
pub extern "C" fn log10(x: f64) -> f64 {
    libm::log10(x)
}
