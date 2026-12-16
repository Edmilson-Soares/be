# BÊ - experimental compiler (Rust + Inkwell + LLVM)

BÊ is a statically typed language with inference and ownership, without a garbage collector, compiled to native code.

    source text -> tokens -> AST -> types and ownership -> BÊ IR (SSA, GVN, SCCP) -> LLVM IR -> object -> executable

A program starts in `fn main()`; the top level of a file only has declarations:

```
const name = "BÊ"

fn main() {
    print("Hello,", name)
}
```

The language is in development. What exists today is described by milestone:

| | |
|---|---|
| `docs/M1.md` | numbers, text, control flow, functions |
| `docs/M2.md` | ownership, references, pointers, calling C |
| `docs/M3.md` | structs, lists, maps, errors, optionals, functions as values |
| `docs/M4.md` | tasks, channels, `select` |
| `docs/M5.md` | `main` and modules |
| `docs/STDLIB.md` | the standard modules: `be:std`, `be:math`, `be:io`, `be:process`, `be:json`, `be:http`, `be:net`, `be:signal`, `be:time`, `be:test` |
| `docs/PACKAGES.md` | projects, `be add`, libraries from git, and code in C, Rust, Zig or Go (`[link]`) |

Where it is going: `docs/SPECIFICATION.md` and `docs/PLAN.md`. How the compiler works: `docs/ARCHITECTURE.md` and `docs/PIPELINE.md`.

## Install

Linux and macOS:

    curl -fsSL https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.sh | sh

Windows:

    powershell -c "iex (irm https://raw.githubusercontent.com/Edmilson-Soares/be/main/install.ps1)"

It installs the latest release in `~/.be/bin`, after checking its SHA-256, and adds that folder to your `PATH`. The same command updates it. `BE_VERSION=0.5.0-beta.1` chooses a version, and `sh install.sh --uninstall` removes it. The files are also in the [releases](https://github.com/Edmilson-Soares/be/releases).

The rest of this page is for building the compiler from its source.

## Requirements
- Rust >= 1.85
- LLVM 19 with headers (`apt install llvm-19-dev libpolly-19-dev libzstd-dev zlib1g-dev`, or `scripts/setup_llvm.sh`) and a linker (`cc`).
  For another LLVM version, change the feature in `Cargo.toml` (e.g. `llvm21-1`) and keep Inkwell pinned.

## Usage
Builds and tests are done with Bazel (`scripts/bazel.sh` points to LLVM 19 and the cache); Cargo still works.

    export BE_STD=--host                                     # the runtime in Rust only for this machine; without it, for the installed targets
    scripts/bazel.sh build //:be
    scripts/bazel.sh test //...                              # everything
    scripts/bazel.sh test //... --nocache_test_results       # validate a milestone: really runs

    cargo build
    cargo test
    cargo run -- run examples/hello.bex                      # runs it at once, in memory (JIT)
    cargo run -- build run examples/hello.bex                # compiles to a native executable and runs it
    cargo run -- check examples/hello.bex                    # only checks it
    cargo run -- build examples/fib.bex -o fib -O2
    cargo run -- build examples/fib.bex --emit be-ir         # tokens|ast|be-ir|llvm-ir|asm|obj
    cargo run -- build examples/fib.bex --emit llvm-ir -O2   # compare -O0 with -O2
    cargo run -- build examples/fib.bex --stats --emit be-ir # metrics and time per phase

| | |
|---|---|
| `be app.bex`, or `be run app.bex` with options | LLVM compiles it in memory and runs it there: it starts in a moment, writes no file and needs no C compiler (only `[link]` does). For development and scripts |
| `be build app.bex` | a native executable, which runs without `be`. To distribute |
| `be build run app.bex` | the same, and runs it. In a project, or with `-o`, the executable stays |

The three have the same optimisation options (`-O0` to `-O3`, `-O0` without one). What comes after the file goes to the program (after `be run app.bex`, what begins with `-` needs a `--` before it), and the exit code of the program is that of `be`. `be jit` is the old name of `be run`.

    be app.bex a b                  # a file that begins with `#!/usr/bin/env be` also runs by itself
    be .                            # the project of this folder; also another folder: be ./tools
    be -e 'print("hi")'             # code, which can use all of `std`
    be -p 'std.math.sqrt(2.0)'      # the value of an expression

While you write a program:

    be --watch app.bex              # runs it again when a .bex, be.toml or .env changes; also `be run --watch`
    be dev                          # a command of [scripts], in be.toml; `be new` writes this one

```toml
[scripts]
dev = "be run --watch"
deploy = 'scp build/app "$SERVER:"'
```

A script runs with the shell in the folder of the project, and receives the arguments that follow its name. The scripts of packages never run. `be check --watch` and `be test --watch` also exist. When a program is stopped to run again it receives `SIGTERM`, and has 3 seconds to end.

`be run`, `be build run`, `be test` and the scripts read the file `.env` of the project (`NAME=value` per line), which `process.env(name)` gives. The variables that the system already has stay, and `BE_DOTENV=0` ignores the file. The executables of `be build` do not read it. It can have passwords: `be new` leaves it out of git.

`be build --target <system>` compiles for another system or processor: `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` (static: they run on any Linux, with nothing installed), `linux-armv7` and `linux-armv6` (static, for 32-bit ARM: see below), the same two with `-gnu` (with the C library of the system), `x86_64-pc-windows-gnu`, `x86_64-apple-darwin` or `aarch64-apple-darwin`. In a project the executable goes to `build/<target>/`. LLVM is ready for all of them; the C compiler that links is another one:

For a Raspberry Pi, compile on your computer and copy the executable, which needs nothing there:

| System of the Raspberry Pi | |
|---|---|
| 64 bits (Pi 3, 4, 5, Zero 2) | `be build app.bex --target linux-arm64`; `be` itself also runs there, with the download `linux-arm64` |
| 32 bits, Pi 2 or later | `be build app.bex --target linux-armv7` |
| 32 bits, any of them (also the first and the Zero) | `be build app.bex --target linux-armv6` |

`uname -m` says which: `aarch64`, `armv7l` or `armv6l`. The 32-bit targets are linked with `zig`; in them, `int` still has 64 bits, `size_t` of C is `usize`, and dates of files after January 2038 are wrong. `be` itself does not run on a system of 32 bits.

- between two Macs, the one of Apple already does it;
- for Linux and Windows, the cross compiler of GCC (`x86_64-linux-gnu-gcc`, `aarch64-linux-gnu-gcc`, `x86_64-w64-mingw32-gcc`);
- for any of them, if that one is missing, [zig](https://ziglang.org/download), or a C compiler in `BE_CC` that compiles for that system.

The exit code is 0, or 1 after an error. `BE_MEMCHECK=1` makes the program report how many values are still alive when it ends.

The programs in `examples/` declare what they print in comments (`// expect-out:`, one per line) and the exit code (`// expect-exit:`). `scripts/smoke.sh` checks them in JIT and native.

## Releases

Pushing a tag with the version that `be --version` prints builds, tests and publishes the compiler for Linux, macOS and Windows, with the VS Code extension (`.github/workflows/release.yml`). The version is `VERSION` in `src/driver/cli.rs`, and also in `Cargo.toml`:

    git tag v0.5.0 && git push origin v0.5.0

`scripts/package.sh macos-x86_64` makes the same package locally, in `dist/`. A program compiled with `be` needs a C compiler (`cc`) on the machine that builds it.

| Platform | |
|---|---|
| `linux-x86_64`, `linux-arm64` | need glibc 2.35 or newer: Ubuntu 22.04, Debian 12 |
| `macos-x86_64`, `macos-arm64` | |
| `windows-x86_64` | a `.zip`; programs need MinGW-w64 (`gcc`) or `clang` |

Download the file of your platform from [Releases](https://github.com/Edmilson-Soares/be/releases):

    tar -xzf be-<version>-<platform>.tar.gz
    mkdir -p ~/.be/bin && mv be-<version>-<platform>/be ~/.be/bin/
    export PATH="$HOME/.be/bin:$PATH"

The executables are not signed by Apple: macOS blocks one that was downloaded with a browser until `xattr -d com.apple.quarantine ~/.be/bin/be`.

On Windows, extract the `.zip` and put `be.exe` in a folder of the `Path`. For the programs, `winget install BrechtSanders.WinLibs.POSIX.UCRT` installs MinGW-w64.

LLVM is inside the executable. 32-bit ARM needs a port first (`docs/PLAN.md`).

To build the compiler itself on Windows, in Git Bash, with Rust, the C++ tools of Visual Studio, `clang-cl` and 7-Zip: `scripts/setup_llvm.sh` and then `CC=clang-cl scripts/install.sh` (Cargo: Bazel is not set up for Windows).

## Projects and packages

    be new hello && cd hello
    be run                          # no file: the project says where it starts
    be test                         # the functions test_* of the files *.test.bex
    be add user/repo@^1.2.0         # a library from GitHub; also any git URL, an archive or ./folder

The details are in `docs/PACKAGES.md`.

## License

MIT, in `LICENSE`.

## VS Code

`editors/vscode` has the extension: highlighting, errors while typing, run, outline, definitions and completion.

    cd editors/vscode && npm ci && npm run package && code --install-extension be-lang.vsix

It finds `be` in the `PATH`, in `~/.be/bin/be` or in the setting `be.path`.

## Optimizer options

With no options, `be` runs the BÊ IR optimizer and its own SSA (pruned `mem2reg`).
`--gvn` and `--sccp` are optional; `--no-ssa` keeps variables in slots (diagnostics);
`--no-opt` turns off all of BÊ's own passes. `--be-opt` and `--ssa` are the explicit forms
of the normal configuration. Details, and what the passes do not see yet, in `docs/PIPELINE.md`.

    python3 bench/bench.py          # benchmarks (use `cargo build --release`)
