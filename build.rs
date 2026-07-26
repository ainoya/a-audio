//! Compile libopus (v1.5.2) straight into the `wasm32-unknown-unknown` module.
//!
//! Why: the two-module design (Rust wasm + a separate emscripten libopus module)
//! forced PCM to cross the module boundary through JS. Compiling libopus into THIS
//! crate puts it in the same linear memory, so decode/encode never copy PCM across
//! a boundary (see CLAUDE.md "Encode: WebM/Opus").
//!
//! This runs ONLY for the wasm32 target. Host builds (`cargo test`/`check`) skip it
//! entirely and use the pure-Rust `opus-decoder` crate for the Opus decode path.
//!
//! Requirements (all provisioned by `mise`): the emsdk clang toolchain (`$EMSDK`) and
//! the libopus source at `native/opus` (fetch with `mise run fetch-opus`). The exact
//! source list lives in `native/opus_sources.txt` (captured from the upstream cmake
//! build); only ~7 external symbols remain and are shimmed in `src/opus_ffi.rs`.

use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=native/opus_shim.c");
    println!("cargo:rerun-if-changed=native/opus_sources.txt");
    println!("cargo:rerun-if-env-changed=EMSDK");

    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return; // Host build: nothing to compile; opus-decoder handles Opus.
    }

    let emsdk = PathBuf::from(
        env::var("EMSDK").expect("EMSDK is not set — build via `mise` (it provisions emsdk)"),
    );
    let clang = emsdk.join("upstream/bin/clang");
    let ar = emsdk.join("upstream/bin/llvm-ar");
    let sysroot_inc = emsdk.join("upstream/emscripten/cache/sysroot/include");
    assert!(clang.exists(), "emsdk clang not found at {}", clang.display());

    let opus = PathBuf::from("native/opus");
    assert!(
        opus.join("celt/celt.c").exists(),
        "libopus source missing at native/opus — run `mise run fetch-opus`"
    );

    let manifest = std::fs::read_to_string("native/opus_sources.txt")
        .expect("native/opus_sources.txt (libopus source manifest) is missing");

    let mut build = cc::Build::new();
    build
        .compiler(&clang)
        .archiver(&ar)
        .no_default_flags(true)
        .warnings(false)
        // Match the verified spike flags exactly (see CLAUDE.md history).
        .flag("--target=wasm32-unknown-unknown")
        .flag("-O2")
        .flag("-DHAVE_CONFIG_H")
        .flag("-DOPUS_BUILD=1")
        .flag("-DVAR_ARRAYS=1")
        .flag(&format!("-isystem{}", sysroot_inc.display()))
        .include(opus.join("build-wasm")) // generated config.h (PACKAGE_VERSION)
        .include(opus.join("include"))
        .include(opus.join("celt"))
        .include(opus.join("silk"))
        .include(opus.join("silk/float"))
        .include(&opus)
        .include(opus.join("src"));

    for line in manifest.lines() {
        let f = line.trim();
        if !f.is_empty() {
            build.file(opus.join(f));
        }
    }
    build.file("native/opus_shim.c");

    build.compile("opusaa");
}
