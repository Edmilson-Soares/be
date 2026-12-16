# BÊ: compiler architecture

```
            be (src/main.rs, src/driver)
                      |
  src/frontend    the language: text -> checked program
                      |
  src/ir          BÊ IR, its verifiers and its passes
                      |
  src/codegen     LLVM 19 via Inkwell
                      |
        JIT  or  object + library of crates/be-std -> native executable
```

| Path | Role |
|---|---|
| `src/frontend/` | the language, from text to BÊ IR (below) |
| `src/ir/` | BÊ IR (`mod.rs`), control-flow graph, verifiers, passes (`opt`, `ssa`, `sccp`, `gvn`) and metrics |
| `src/codegen/` | BÊ IR to LLVM IR (`llvm.rs`), the bodies of the internal `__be_*` helpers (`helpers.rs`), optimization, object files and JIT |
| `src/driver/` | the command line (`cli.rs`) and the order of the phases (`mod.rs`) |
| `src/types/` | the few types BÊ IR knows: `i32`, `i64`, `f64`, `bool`, `str`, unit |
| `src/diag.rs` | error messages with file, line and column |
| `crates/be-std` | in Rust: the runtime (`runtime/`: printing, text, lists, maps, errors, tasks and channels) and the native side of `be:*` (`base/`, `system/`, `network/`). It is linked into the compiler, for the JIT, and goes compiled for each target inside the compiler (`prebuilt/std.pack`, made by `scripts/std.sh`), for `be build` |

## Frontend

| File | Role |
|---|---|
| `lexer.rs`, `parser.rs`, `ast.rs` | text to tokens to AST; only declarations at the top level |
| `modules.rs` | finds `main`, reads the imported files, resolves names and joins everything in one program |
| `check.rs` | types: inference, specialization of functions by argument type, errors and optionals; produces the typed program |
| `own.rs` | ownership: moves, borrows and views |
| `lower.rs` | typed program to BÊ IR, including where each value is freed |
| `runtime.rs` | the boundary with `crates/be-std` |

The types of the language live in `check.rs`. By the time a program is in BÊ IR, sized integers are `i64` values with range checks, and structs, lists and maps are addresses handled by the runtime.

## Runtime

The same C file is used in two ways: it is linked into the compiler, for `be jit`, and its source is compiled and linked into each native executable that needs it. That is why `be build` and `be run` need a C compiler (`cc`) on the machine.

## Tests

| | |
|---|---|
| `tests/m1` to `tests/m5` | programs of each milestone, in JIT and native, with several pass configurations, checking output and memory; and programs the compiler has to refuse |
| unit tests | inside `src/` |
| `examples/`, `bench/programs/` | programs with a known result; `bench/` also measures the compiler |

The phases and what each one guarantees are in `PIPELINE.md`.
