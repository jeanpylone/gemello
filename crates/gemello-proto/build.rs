fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Use a vendored protoc so contributors don't need it installed.
    // SAFETY: build scripts are single-threaded.
    unsafe { std::env::set_var("PROTOC", protoc_bin_vendored::protoc_bin_path()?) };
    tonic_prost_build::configure().compile_protos(&["proto/gemello/v1/agent.proto"], &["proto"])?;
    Ok(())
}
