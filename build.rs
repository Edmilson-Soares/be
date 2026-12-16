// The C runtime is linked into the compiler for the JIT; native executables
// compile the same source at link time (see src/frontend/runtime.rs).
fn main() {
    println!("cargo:rerun-if-changed=runtime/be_rt.c");
    println!("cargo:rerun-if-changed=std/math.c");
    cc::Build::new().file("runtime/be_rt.c").file("std/math.c").opt_level(2).compile("be_rt");
}
