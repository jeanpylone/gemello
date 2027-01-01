//! Carries a small ffmpeg (`deploy/ffmpeg/build.sh`) in the program, when
//! `GEMELLO_FFMPEG` says where it was built. Linux only.

use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=GEMELLO_FFMPEG");
    println!("cargo::rustc-check-cfg=cfg(carried_ffmpeg)");
    let Some(from) = std::env::var_os("GEMELLO_FFMPEG").filter(|v| !v.is_empty()) else {
        return;
    };
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    println!("cargo::rerun-if-changed={}", from.display());
    let to = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("ffmpeg");
    std::fs::copy(&from, &to).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
    println!("cargo::rustc-cfg=carried_ffmpeg");
}
