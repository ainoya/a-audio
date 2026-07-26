/*
 * Thin C wrapper around libopus, compiled straight into the Rust
 * `wasm32-unknown-unknown` module by `build.rs` (NOT via emscripten).
 *
 * This is the in-module counterpart of `opus_encoder.c`: it exposes the same
 * `aa_opus_*` surface but without `<emscripten.h>` / EMSCRIPTEN_KEEPALIVE, so
 * it links with the wasm-bindgen crate. Because libopus and the Rust code now
 * share ONE linear memory, PCM never crosses a module boundary (see CLAUDE.md
 * "Encode: WebM/Opus"). Rust declares these in `src/opus_ffi.rs`; the FFI
 * reference is what keeps them from being dead-stripped, so no export attribute
 * is needed.
 */
#include <stddef.h>
#include <opus.h>

OpusEncoder *aa_opus_create(int sample_rate, int channels, int bitrate) {
    int err = 0;
    OpusEncoder *enc = opus_encoder_create(sample_rate, channels, OPUS_APPLICATION_AUDIO, &err);
    if (err != OPUS_OK || enc == NULL) {
        return NULL;
    }
    opus_encoder_ctl(enc, OPUS_SET_BITRATE(bitrate));
    return enc;
}

/* Encode one frame of interleaved float PCM. `frame_size` is samples per channel. */
int aa_opus_encode(OpusEncoder *enc, const float *pcm, int frame_size,
                   unsigned char *out, int max_out) {
    return opus_encode_float(enc, pcm, frame_size, out, max_out);
}

void aa_opus_destroy(OpusEncoder *enc) {
    if (enc != NULL) {
        opus_encoder_destroy(enc);
    }
}

OpusDecoder *aa_opus_dec_create(int sample_rate, int channels) {
    int err = 0;
    OpusDecoder *dec = opus_decoder_create(sample_rate, channels, &err);
    return (err == OPUS_OK) ? dec : NULL;
}

/* Decode one Opus packet into interleaved float PCM. `frame_size` is the output
 * buffer capacity in samples per channel. Returns samples per channel, or <0. */
int aa_opus_dec_decode(OpusDecoder *dec, const unsigned char *data, int len,
                       float *pcm, int frame_size) {
    return opus_decode_float(dec, data, len, pcm, frame_size, 0);
}

void aa_opus_dec_destroy(OpusDecoder *dec) {
    if (dec != NULL) {
        opus_decoder_destroy(dec);
    }
}
