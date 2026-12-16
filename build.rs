// What is in C of the runtime is linked into the compiler for the JIT; native executables
// compile the same source at link time (see src/frontend/runtime.rs).
fn main() {
    println!("cargo:rerun-if-changed=runtime/be_rt.c");
    println!("cargo:rerun-if-changed=std");
    assert!(std::path::Path::new("prebuilt/std.pack").exists(), "run scripts/std.sh first");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // the same main stack as on the other systems: `be jit` runs the program in this process
        println!("cargo:rustc-link-arg=/STACK:8388608");
    }
    let modules = std::fs::read_dir("std").expect("std/").map(|e| e.expect("std/").path());
    cc::Build::new()
        .file("runtime/be_rt.c")
        .files(modules.filter(|p| p.extension().is_some_and(|e| e == "c")))
        .opt_level(2)
        .compile("be_rt");
}
