//! End-to-end decode tests.
//!
//! Fixtures in `tests/fixtures/` are generated with ffmpeg (a test-time tool only —
//! it is never linked into the library). Each is 1s of a 440 Hz stereo sine at 48 kHz:
//!   ffmpeg -f lavfi -i "sine=frequency=440:duration=1:sample_rate=48000" -ac 2 \
//!          -c:a <libopus|libvorbis|aac> <out>
//!
//! These assert the pure-Rust decode path turns real encoded files into sane PCM
//! without panicking — i.e. "encode (ffmpeg) -> decode (us) succeeds without breaking".

use a_audio::decode;

/// Every fixture is 1 second of 48 kHz stereo.
const EXPECTED_RATE: u32 = 48_000;
const EXPECTED_CHANNELS: u16 = 2;

fn assert_sane(bytes: &[u8], label: &str) {
    let audio = decode::decode(bytes).unwrap_or_else(|e| panic!("{label}: decode failed: {e}"));

    assert_eq!(audio.sample_rate, EXPECTED_RATE, "{label}: sample rate");
    assert_eq!(audio.channels, EXPECTED_CHANNELS, "{label}: channels");

    let frames = audio.frames();
    // A 1-second clip should yield roughly 48k frames; allow generous slack for codec
    // priming/padding while still catching a silently-empty or truncated decode.
    assert!(
        (24_000..=52_000).contains(&frames),
        "{label}: implausible frame count {frames}"
    );

    // No NaN/Inf, and the tone must actually carry energy (not digital silence).
    assert!(audio.samples.iter().all(|s| s.is_finite()), "{label}: non-finite samples");
    let peak = audio.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.01, "{label}: signal is essentially silent (peak {peak})");
}

#[test]
fn decodes_opus_in_webm() {
    assert_sane(include_bytes!("fixtures/tone.opus.webm"), "opus/webm");
}

#[test]
fn decodes_vorbis_in_webm() {
    assert_sane(include_bytes!("fixtures/tone.vorbis.webm"), "vorbis/webm");
}

#[test]
#[cfg(feature = "aac-decoder")]
fn decodes_aac_in_m4a() {
    assert_sane(include_bytes!("fixtures/tone.aac.m4a"), "aac/m4a");
}

#[test]
#[cfg(not(feature = "aac-decoder"))]
fn rejects_aac_without_opt_in_feature() {
    let err = decode::decode(include_bytes!("fixtures/tone.aac.m4a"))
        .expect_err("AAC must be disabled in the default build");
    assert!(
        err.to_string().contains("aac-decoder"),
        "error should explain how to opt in: {err}"
    );
}

#[test]
fn rejects_garbage() {
    assert!(decode::decode(b"not an audio file at all").is_err());
}
