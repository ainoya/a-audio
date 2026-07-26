//! Unified error type. Every public fallible function returns [`AudioError`],
//! which converts into a JS exception at the wasm-bindgen boundary.

use wasm_bindgen::{JsError, JsValue};

#[derive(Debug)]
pub enum AudioError {
    /// The container/codec could not be recognized from the input bytes.
    UnsupportedFormat(String),
    /// A container (demux/mux) level failure.
    Container(String),
    /// A codec (decode/encode) level failure.
    Codec(String),
    /// The requested capability exists in the API but is not implemented yet.
    NotImplemented(&'static str),
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AudioError::UnsupportedFormat(m) => write!(f, "unsupported format: {m}"),
            AudioError::Container(m) => write!(f, "container error: {m}"),
            AudioError::Codec(m) => write!(f, "codec error: {m}"),
            AudioError::NotImplemented(m) => write!(f, "not implemented: {m}"),
        }
    }
}

impl std::error::Error for AudioError {}

/// Bridge to JS: `AudioError` becomes a thrown JS `Error` on the JS side.
///
/// We construct a real `Error` (via `JsError`) rather than throwing a bare string,
/// so callers get a proper `err.message` and `err instanceof Error === true`.
impl From<AudioError> for JsValue {
    fn from(e: AudioError) -> Self {
        JsError::new(&e.to_string()).into()
    }
}

pub type Result<T> = std::result::Result<T, AudioError>;
