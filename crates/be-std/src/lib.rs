//! The native side of the standard library of BÊ. Each module of `std/*.bex` declares what it needs
//! with `extern fn`, and the functions are here, by area, with the C calling convention.
//!
//! The crate is used twice: linked into the compiler, for `be jit`, and as a static library that the
//! compiler carries for each target (`scripts/std.sh`), which `be build` links into the programs.
//!
//! BÊ programs run on one thread: the state of the modules is in `Global`, without locks.
#![allow(clippy::missing_safety_doc)] // the only callers are the modules, which know the rules

pub mod base;
pub mod global;
