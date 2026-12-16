# BÊ v0.5: plan

Status: **M1** (`docs/M1.md`) and **M2 partial** (`docs/M2.md`, `Box<T>` missing). M1 and M2 validated on Linux and macOS. The reference is now `SPECIFICATION.md`: **no GC**, with ownership; whatever here talks about GC is outdated.

## Goal

A professional compiler with Fogu's syntax (`../fogulang/lang/docs/grammar.md`), static typing with inference and native executables.

## Decisions

| Topic | Decision |
|---|---|
| Syntax | Fogu's |
| Semantics | static with inference; run-time behavior follows Fogu (messages, truthiness, `print` format) |
| Base | BÊ IR, its passes and the LLVM backend, with a new frontend (`docs/ARCHITECTURE.md`) |
| Backend | official LLVM 19.1.7, installed in `.toolchain/` |
| Builds | Bazel (requested as "blaze"), on top of Cargo |
| Platforms | macOS and Linux, x86_64 and arm64; x86_64 is tested here (Linux in the Lima VM `ubuntu`), arm64 only in GitHub Actions |

## Language

- Program: `fn main() { ... }`, only in the entry file; the top level of a file only has declarations (`docs/M5.md`). Unlike Fogu, there are no top-level statements.
- Types: `int`, `float`, `bool`, `str`, `duration`, sized (`int8` … `uint64`, `float32`), `nil`, `T?`, unions, `any`.
- Compound: `list<T>`, `map<K, V>`, tuples, ranges, `struct` with methods and `embed`, `interface`, generics, functions and closures.
- Control: `if`, `while`, `loop`, `for in`, `match`, `defer`, `break`, `continue`.
- Errors as values: `error`, `?`, destructuring, `?.`, `??`.
- Concurrency: `be f()` launches a task (the place of Fogu's `fg f()`), with `chan`, `select`, `timeout` and deadlock detection.
- Modules: `import` / `export` between files; packages from git, archives and folders (`docs/PACKAGES.md`).

## Standard library

Nothing is global beyond the built-in functions (`print`, `len`, `typeof` and the conversions). Each module is imported, with Fogu's syntax:

```
import std from "be:std"
import sync from "be:sync"
import { Mutex } from "be:sync"
```

Without the `import`, the name does not exist. Names use `be:` (like `fogu:`), never `be.`.

| Module | Content |
|---|---|
| `be:std` | gathers the base modules |
| `be:sync` | the same style and API as `fogu:sync`: `Mutex`, `WaitGroup`, `Once`, `Atomic`, `Semaphore` |
| `be:io` | files, directories, paths (fs, path), processes, environment |
| `be:net` | TCP and UDP (client and server), integrated into the scheduler |
| `be:stream` | read and write streams with backpressure, common to files, sockets, HTTP and gRPC |
| `be:http` | server and client: HTTP/1.1 **done**; TLS and HTTP/2 after `be:tls` |
| `be:protobuff` | Protocol Buffers (proto3): encoding, decoding and BÊ code generation from `.proto` |
| `be:grpc` | server and client: unary and streaming in both directions, deadlines, cancellation, statuses |
| `be:cli` | the same style and API as `fogu:cli`: prompts (`input`, `password`, `confirm`, `select`, `multiSelect`), colors and styles, terminal, spinners and bars, tables, arguments (needs lists, structs and errors, M3; and modules, M5) |
| `be:event` | `EventEmitter`: `on`, `once`, `off`, `emit`; connected to streams, channels, HTTP and the other modules (needs generics) |
| `be:sqlx` | SQL databases like `fogu:sql`: SQLite, PostgreSQL and MySQL/MariaDB by URL (see below) |
| `be:math` | **done** (`docs/STDLIB.md`) |
| `be:time`, `be:json` | like the equivalent `fogu:*` |

### Security and other modules

Requested: `ssh`, `tls`, `password`, `oidc`, `jwt` and others. The API follows the module of Fogu with the same name; `be:oidc` has none there. In the order in which each one becomes possible:

| Module | Content | Needs |
|---|---|---|
| `be:crypto` | SHA-2, HMAC, random bytes, hexadecimal and Base64, comparison in constant time | nothing: first, because the others use it |
| `be:password` | Argon2id: hash and verify | `be:crypto` |
| `be:jwt` | create and verify; HS256 first, then RS256, ES256 and EdDSA with key sets (JWKS) | `be:crypto`, `be:json`, `be:time`; the public keys, a library |
| `be:log`, `be:csv`, `be:toml`, `be:regex` | like the equivalent `fogu:*` | nothing |
| `be:tls` | client and server over `be:net`, with the certificates of the system | `be:net` with bytes, a library |
| `be:http` with HTTPS, `be:websocket`, `be:mail` | like the equivalent `fogu:*` | `be:tls` |
| `be:oidc` | OpenID Connect client: discovery, code flow with PKCE, verification of the ID token | HTTPS, `be:jwt` with public keys |
| `be:ssh` | commands, files (SFTP) and tunnels, with keys and `known_hosts` | `be:net` with bytes, a library |

- Protocols and public-key algorithms are not written here: they come from audited libraries.
- These libraries link native code in the way that `[link]` already does for projects (`docs/PACKAGES.md`).
- A value of bytes is needed before `be:tls` and `be:ssh`: today the data of `be:net` is text.

### `be:sqlx`

Request: like `fogu:sql`, which uses SQLx and chooses the engine by the URL scheme.

```
import sqlx from "be:sqlx"

fn main() {
    const db = sqlx.open("sqlite://shop.db")?
    db.exec("CREATE TABLE IF NOT EXISTS t (id INTEGER PRIMARY KEY, name TEXT)")?
    db.run("INSERT INTO t (name) VALUES (?)", ["BÊ"])?      // affected rows
    for row in db.query("SELECT * FROM t WHERE id > ?", [0])? { print(row.text("name")) }
    const one = db.one("SELECT * FROM t WHERE name = ?", ["BÊ"])?   // row or nil
    db.begin()?
    db.commit()?        // or db.rollback()?
    db.close()
}
```

- Same operations: `open`, `exec`, `run`, `query`, `one`, `begin`, `commit`, `rollback`, `close`, `driver`; parameters always `?`.
- Connection and query failures are `error` values.
- **Needs first:** modules (M5).
- **Rows (recommendation from the M4 review):** an opaque `Row` type with typed accessors that return the value and the error: `row.text("name"): (String?, error)`, `row.int("id"): (int?, error)`, `row.float(...)`, `row.bool(...)`. `nil` is SQL `NULL`; the `error` is a nonexistent column or incompatible type. Texts are copied: views over the row are left for when there is a lifetime model that can express them.
- **To be closed at the time:** conversion between SQL and BÊ types, prepared parameters of different types in a list, transactions and freeing of rows. Mapping to `struct` can come with generics (M6).
- **Integration:** the same library (SQLx) in a native Rust library, via FFI. Waits must yield to the M4 scheduler without blocking other tasks.

### The libraries are a set

Requirement: the modules work with each other through common contracts, defined **before** the first module that uses them. None invents its own.

| Contract | Used by |
|---|---|
| `Reader` / `Writer` / `Stream` (`be:stream`) | `io`, `net`, `http`, `grpc`, `cli`, processes |
| `EventEmitter` (`be:event`) | streams, `net`/`http`/`grpc` servers and clients |
| `chan<T>` channels (M4) | delivery between tasks; a stream and an emitter can be read as a channel |
| `Result<T, E>` errors and `?` (M3) | all |
| cancellation and deadlines | all that block |
| deterministic closing at end of scope (ownership) | files, sockets, streams, emitters |

Ownership: a channel **moves** the value; an `emit` **lends it** to the listeners, because there may be several. Integration is proven with tests that cross modules (for example, an HTTP body read as a stream and forwarded through a channel).

## Tools

`be run | build | build run | check | fmt | test`, and a VS Code extension (`editors/vscode`). `fmt` does not exist yet.

### Running and compiling

| Task | State |
|---|---|
| one `be` with the compiler and the runtime: `be run` in memory, with the JIT; `be build`; `be build run` | **done** in 0.5.0-beta.3 |
| LLVM through [Inkwell](https://github.com/TheDan64/inkwell), the only interface of `src/codegen` | **done** |
| `llvm-sys` directly | only for what Inkwell does not give, in a function of its own that says why, and from the one that Inkwell exports (`inkwell::llvm_sys`), so that there is a single version. Today it is one call: `LLVMAddSymbol`, for the JIT on Windows |
| keep the object code of `be run` between runs, by the hash of the sources, the options and the version | next: measure first, with a program of several modules |
| compile each function when it is called for the first time (ORC, lazy) | after that, if the start of large programs needs it; here `llvm-sys` may be necessary |
| the short forms of the CLI of Fogu: `be app.bex args`, `be .`, `be -e`, `be -p`, `#!/usr/bin/env be` | **done** in 0.5.0-beta.3 |
| `--watch`, `[scripts]` in `be.toml` (`be dev`) and `.env` | **done** |
| the others: `be doc`, a REPL | not started |

## Architecture of what is missing

- **IR:** add `f64`, pointers, indirect calls and checked arithmetic. SSA, GVN, SCCP and the verifiers come to cover them.
- **Runtime:** library linked into each executable, with a documented internal ABI (in M1 it is C; it moves to Rust in M2): `memory`, `string`, `error`, `task`, `channel`, `sync`, `io`, `net`, `platform/{linux,macos}`.

## Programs and compiler without dependencies

Request: as in Go, the executable of `be` and the programs that it makes need nothing installed.

| | State |
|---|---|
| Linux programs | **done** with `--target linux-x86_64`, `linux-arm64`, `linux-armv7` and `linux-armv6`: static, with musl |
| macOS programs | only `libSystem`, which is part of the system (Go does the same) |
| Windows programs | only DLLs of the system |
| `be build` without a C compiler | `be` brings the runtime and the modules already compiled for each target, the C library (musl, MinGW-w64) and a linker (`lld`, part of LLVM). Any system then builds for all |
| `be` on Linux | today it needs glibc 2.35; static, as its programs. `be run` with `[link]` loads a library, which a static program cannot do: there it builds and runs an executable |

A C compiler will only be needed for the C files of `[link]`.

## Several cores

Request: tasks on several cores (M:N), in the style of Fogu and efficient for BÊ. The first part is **done**, with `BE_CORES` (`docs/M4.md`): the scheduler of each core, channels between cores, and the compiler choosing the tasks (`src/frontend/cores.rs`). Without the variable a program uses one core.

Sockets and `be:http` on every core are **done** too.

Missing, in this order: files and names without stopping a core; an option in the program or in `be.toml`; deciding whether several cores become the default, which changes the order of what tasks print.

Fogu has one interpreter, scheduler and reactor for each thread (`sync.Worker`), a task never leaves the thread where it started, and values cross as copies. BÊ keeps the first two and does not need the copies: a task already receives only copies or values that it owns, so it can start on any core with the same `be f(x)`.

- **One scheduler for each core**, with its own tasks, timers and wait for the network. A task that has not started yet may go to a core without work; after it starts it stays there, so the state of the native modules (`TEXT`, `ITEMS`) belongs to a thread and needs no locks.
- **Shared:** channels and functions as values, with atomic counts, and a lock in each channel.
- **Global `let`:** the compiler knows which functions reach one. Their tasks stay on the main thread, as today; the others may go anywhere. No program has a data race, and none has to change.
- **One core:** a program without `be` pays nothing: the other threads start with the first task that may leave.

To measure before the design is closed:

| Question | Proof |
|---|---|
| a core without work while another has too much | tasks of very different lengths: total time against the ideal, and the slowest 1% |
| a task that computes and never waits | lateness of a 10 ms timer on the same core (Fogu: as long as the computation) |
| native calls that block: files, names, the input on Windows | a pool of threads against a call on the core |
| cost of atomic counts and locks | `bench/` and channels with one core: at most 5% slower than today |
| cancelling, signals and the end of `main` with tasks on other cores | programs in `tests/`, with the check of leaks and ThreadSanitizer |

`be:http` does not show any of this in its API: the same program uses one core or all of them.

## Platforms that Fogu has and BÊ does not

| Platform | What is missing |
|---|---|
| Windows x86 (32-bit) and arm64 | x86_64 is done (fibers, MinGW-w64 or clang to link); the others need an LLVM and a machine to test them |
| Linux armv7 and armv6 | programs **done** (`--target linux-armv7`, `linux-armv6`), tested with QEMU; not yet on a real Raspberry Pi. `be` itself needs a 32-bit LLVM |

## Open decisions

To be closed before the indicated milestone.

| Decision | Proposal | Before |
|---|---|---|
| Numeric representation | `int` = i64, `float` = f64, no implicit conversions, overflow is an error (**applied in M1**); `duration` in nanoseconds | closed in M1, `duration` in M4 |
| Memory model | no GC: ownership and borrowing (rules to be formalized) | M2 |
| Errors and optionals | **decided:** as in Fogu (`return v, err`, `const v, err = f()`, `?`), with a separate `T?` for absence; there is no `Result<T, E>` | M3 |
| Concurrency | **decided and applied** (`docs/M4.md`): cooperative tasks on one thread, the program ends with `main`, no borrows between tasks; cancellation is left to M5 | M4 |
| TLS and HTTP/2 | link existing C libraries (OpenSSL and nghttp2) instead of writing them from scratch | M7 |

## Milestones

Each milestone closes with tests in JIT and native, on macOS and Linux, comparing the output with that of `fogu` on the common programs, and with the IR verifiers updated.

| Milestone | Delivery |
|---|---|
| M0 | LLVM 19, macOS and Linux, v0.4 regression |
| M1 | `int`, `float`, `str`, `print`, templates, `for`, ranges, inference, numeric semantics (`docs/M1.md`) |
| M2 | runtime ABI, strings, memory model |
| M3 | `list`, `map`, `struct`, tuples, optionals, unions, errors, `match`, `defer`, closures |
| M4 | scheduler, `be f()`, channels, `select`, `timeout` |
| M5 | `import`/`export`, `be:sync`, `be:io`, `be:net`, `be:time`, `be:math`, `be:json`, `be:sqlx` |
| M6 | interfaces, generics, `any`, `check`, `fmt`, `test`, Bazel, VS Code, packages |
| M7 | `be:stream`, `be:event`, `be:http`, `be:protobuff`, `be:grpc` |

### Order within M7

| Module | Needs |
|---|---|
| `be:stream` | interfaces and generics (M6), channels (M4), `[u8]` and ownership (M2, M3) |
| `be:protobuff` | structs, lists, maps (M3), modules (M5) |
| `be:http` | `be:net` (M5), `be:stream`, FFI for TLS and HTTP/2 |
| `be:grpc` | `be:http` (HTTP/2) and `be:protobuff` |

### TLS and HTTP/2: to close before M7

Proposal: OpenSSL (TLS) and nghttp2 (HTTP/2) via FFI, instead of writing them from scratch. Still to close:

1. Library versions and update policy.
2. Integration and dependency management on macOS and Linux.
3. FFI boundary, ownership and release of resources.
4. Errors, certificates and TLS configuration.
5. Interoperability and security tests.
