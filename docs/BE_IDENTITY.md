# BÊ: identity decision and transition

Status: **identity decided; rename applied to the code on 2026-12-16 (pending validation).**

## Decided

| | |
|---|---|
| Public name | BÊ (international: BE) |
| Category | Programming Language & Compiler |
| Tagline | Native by Design. |
| Extension | `.bex` |
| CLI | `be` |
| Components | BÊ Compiler, BÊ Runtime, BÊ CLI, BÊ Docs, BÊ Ecosystem |
| Colors | `#111318`, `#8B7CFF`, `#F5F5F5`, `#737780` |
| Typography | Space Grotesk (headings), Inter (interface), JetBrains Mono (code) |
| Symbol | São Tomé dwarf ibis (*Bostrychia bocagei*), geometric |
| Narrative | the word "bê" from Forro creole; "Born in São Tomé. Built for the World." |

Nox becomes the former name of the project. The change does not alter the architecture or the semantics.

## Project language

Everything in the project is written in English.

## The rename

Everything that was called `nox` becomes `be`, with no alias period:

| Before | Now |
|---|---|
| binary and *crate* `nox` | `be` |
| `.nox` files | `.bex` |
| `nox f()` (launch a task) | `be f()` |
| `"nox:std"` | `"be:std"` |
| `NOX_MEMCHECK` | `BE_MEMCHECK` |
| `runtime/nox_rt.c`, `nox_*` symbols | `runtime/be_rt.c`, `be_*` |

Left as it was, because it is a record of the past: `docs/M4_manifesto.sha256`. The project folder (`projects/nox`) was not renamed.

Still missing: final logo, registration of the extension in editors, domains.

## To fix before publishing material

The brand rule is to communicate only what is implemented. Today:

- the runtime was written in C (`runtime/be_rt.c`) at the time; it is now in Rust (`crates/be-std`), as the compiler is;
- `be fmt` does not exist;
- "Superior Performance", in the proposed image, has no comparative measurement to support it.

The ibis drawing must be validated against zoological references of the species.
