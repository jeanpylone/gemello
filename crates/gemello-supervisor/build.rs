fn main() {
    // Updates must be built for the exact same target as the running binary.
    println!(
        "cargo:rustc-env=GEMELLO_TARGET={}",
        std::env::var("TARGET").expect("TARGET is set by cargo")
    );
    println!("cargo:rerun-if-changed=keys/release.pub");
}
