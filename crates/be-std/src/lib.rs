//! The runtime of BÊ and the native side of its standard library. The compiler calls the functions of
//! `runtime`, and each module of `std/*.bex` declares with `extern fn` those that it needs: they are
//! here by area, with the C calling convention.
//!
//! The crate is used twice: linked into the compiler, for `be jit`, and as a static library that the
//! compiler carries for each target (`scripts/std.sh`), which `be build` links into the programs.
//!
//! A program runs on one thread, so the state of the runtime and of the modules has no locks.
// the only callers are the compiler and the modules, which know the rules of each function
#![allow(clippy::missing_safety_doc, clippy::not_unsafe_ptr_arg_deref)]

pub mod base;
pub mod buffer;
pub mod global;
pub mod network;
pub mod runtime;
pub mod system;
