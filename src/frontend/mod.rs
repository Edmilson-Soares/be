//! The BÊ compiler: Fogu syntax with inferred static typing, modules and tasks.
//! text -> tokens -> AST -> type checking -> ownership -> BÊ IR.

pub mod ast;
pub mod check;
pub mod lexer;
pub mod lower;
pub mod modules;
pub mod own;
pub mod parser;
pub mod runtime;

use crate::ir;

/// Each level of an expression takes some stack, and the limits of the parser allow many levels.
/// The memory is only reserved: a small program uses a few pages.
const STACK: usize = 1 << 30;

/// Runs `f` with enough stack for any program that the parser accepts.
pub fn on_large_stack<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        let thread = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, f).expect("no memory for the compiler");
        thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// Compiles the program to verified BÊ IR; also returns the number of functions.
pub fn compile(src: &str, file: &str) -> Result<(ir::Module, usize), String> {
    on_large_stack(|| pipeline(src, file))
}

fn pipeline(src: &str, file: &str) -> Result<(ir::Module, usize), String> {
    let mut sources = modules::Sources::default();
    let program = modules::load(src, file, &mut sources).map_err(|d| sources.render(&d))?;
    let show = |d| sources.render(&d);
    let mut typed = check::check(&program).map_err(show)?;
    own::check(&mut typed).map_err(show)?;
    let module = lower::lower(&typed);
    crate::driver::check_ir(&module, "lowering")?;
    Ok((module, program.functions.len()))
}
