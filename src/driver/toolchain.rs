//! The C compiler of the machine, which compiles the runtime and links the executables.

use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Toolchain {
    command: String,
    /// What to compile for, when the C compiler decides it: on Windows there are two C libraries.
    pub triple: Option<&'static str>,
}

/// `BE_CC`, or the first one that exists.
pub fn find() -> Result<Toolchain, String> {
    let chosen = std::env::var("BE_CC").ok().filter(|c| !c.is_empty());
    let names = match &chosen {
        Some(c) => vec![c.as_str()],
        None if cfg!(windows) => vec!["gcc", "clang", "cc"],
        None => vec!["cc", "clang", "gcc"],
    };
    let mut last = String::new();
    for name in names {
        match Command::new(name).arg("-dumpmachine").output() {
            Ok(o) if !cfg!(windows) => {
                let _ = o;
                return Ok(Toolchain { command: name.to_string(), triple: None });
            }
            Ok(o) => match windows_triple(String::from_utf8_lossy(&o.stdout).trim()) {
                Some(triple) => return Ok(Toolchain { command: name.to_string(), triple: Some(triple) }),
                None => last = format!("`{name}` does not compile for 64-bit Windows"),
            },
            Err(e) => last = format!("could not run `{name}`: {e}"),
        }
    }
    let note = if cfg!(windows) {
        "\ninstall one, such as MinGW-w64: winget install BrechtSanders.WinLibs.POSIX.UCRT"
    } else {
        ""
    };
    Err(format!("no C compiler available ({last}){note}"))
}

/// The target for LLVM, from what the C compiler says of itself.
fn windows_triple(machine: &str) -> Option<&'static str> {
    if !machine.starts_with("x86_64") {
        None
    } else if machine.contains("mingw") || machine.contains("windows-gnu") {
        Some("x86_64-pc-windows-gnu")
    } else if machine.contains("msvc") {
        Some("x86_64-pc-windows-msvc")
    } else {
        None // cygwin has another C library
    }
}

impl Toolchain {
    pub fn link(&self, object: &Path, sources: &[PathBuf], out: &Path) -> Result<(), String> {
        let msvc = self.triple.is_some_and(|t| t.ends_with("msvc"));
        let mut command = Command::new(&self.command);
        command.arg(object);
        if !sources.is_empty() {
            command.arg("-O2").args(sources);
            if !msvc {
                command.arg("-lm");
            }
            if self.triple.is_some() && !msvc {
                command.arg("-lws2_32"); // be:net; with clang, std/net.c says it
            } else if cfg!(target_os = "linux") {
                command.arg("-pthread"); // be:net, before glibc 2.34
            }
        }
        // the same main stack as on the other systems
        match self.triple {
            Some(_) if msvc => _ = command.arg("-Wl,/STACK:8388608"),
            Some(_) => _ = command.args(["-Wl,--stack,8388608", "-static"]),
            None => {}
        }
        let o = command.arg("-o").arg(out).output().map_err(|e| format!("could not run `{}`: {e}", self.command))?;
        if o.status.success() {
            return Ok(());
        }
        // Microsoft's linker writes its errors to stdout
        Err(format!("linker `{}` failed:\n{}{}", self.command, String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }
}

#[cfg(test)]
mod tests {
    use super::windows_triple;

    #[test]
    fn windows_compilers() {
        assert_eq!(windows_triple("x86_64-w64-mingw32"), Some("x86_64-pc-windows-gnu"));
        assert_eq!(windows_triple("x86_64-w64-windows-gnu"), Some("x86_64-pc-windows-gnu"));
        assert_eq!(windows_triple("x86_64-pc-windows-msvc19.44.35207"), Some("x86_64-pc-windows-msvc"));
        for other in ["i686-w64-mingw32", "x86_64-pc-cygwin", "aarch64-pc-windows-msvc", ""] {
            assert_eq!(windows_triple(other), None, "{other}");
        }
    }
}
