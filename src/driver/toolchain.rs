//! The C compiler of the machine, which compiles the runtime and links the executables.

use super::target::{self, System, Target};
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Toolchain {
    command: String,
    /// What comes before the other arguments, such as `cc -target x86_64-linux-gnu`.
    arguments: Vec<String>,
    system: System,
    /// What to compile for, when the C compiler decides it: on Windows there are two C libraries.
    pub triple: Option<&'static str>,
}

fn chosen() -> Option<String> {
    std::env::var("BE_CC").ok().filter(|c| !c.is_empty())
}

/// For a target: `BE_CC`, the C compiler of Apple between two Macs, the cross compiler of GCC, or `zig`.
pub(super) fn find_for(target: Option<&'static Target>) -> Result<Toolchain, String> {
    let Some(target) = target.filter(|t| !t.is_host()) else { return find() };
    let toolchain = |command: &str, arguments: &[&str]| Toolchain {
        command: command.to_string(),
        arguments: arguments.iter().map(|a| a.to_string()).collect(),
        system: target.system,
        triple: Some(target.triple),
    };
    if target.system == System::MacOs && target::host() == System::MacOs {
        let arch = if target.arch == "aarch64" { "arm64" } else { target.arch };
        return Ok(toolchain(chosen().as_deref().unwrap_or("cc"), &["-arch", arch]));
    }
    if let Some(command) = chosen() {
        let o = Command::new(&command).arg("-dumpmachine").output().map_err(|e| format!("could not run `{command}` (BE_CC): {e}"))?;
        let machine = String::from_utf8_lossy(&o.stdout);
        if !target.matches(machine.trim()) {
            return Err(format!("`{command}` (BE_CC) compiles for `{}`, not for `{}`", machine.trim(), target.name));
        }
        return Ok(toolchain(&command, &[]));
    }
    let exists = |command: &str, argument: &str| Command::new(command).arg(argument).output().is_ok_and(|o| o.status.success());
    if let Some(gcc) = target.gcc.filter(|gcc| exists(gcc, "-dumpmachine")) {
        return Ok(toolchain(gcc, &[]));
    }
    if exists("zig", "version") {
        // without optimisation, zig adds checks that need its own library
        return Ok(toolchain("zig", &["cc", "-target", target.zig, "-fno-sanitize=undefined"]));
    }
    let or = target.gcc.map_or(String::new(), |gcc| format!(", or `{gcc}`"));
    Err(format!("no C compiler for `{}`: install zig (https://ziglang.org/download){or}", target.name))
}

/// For this machine: `BE_CC`, or the first one that exists.
pub fn find() -> Result<Toolchain, String> {
    let chosen = chosen();
    let toolchain = |command: &str, triple| Toolchain { command: command.to_string(), arguments: Vec::new(), system: target::host(), triple };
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
                return Ok(toolchain(name, None));
            }
            Ok(o) => match windows_triple(String::from_utf8_lossy(&o.stdout).trim()) {
                Some(triple) => return Ok(toolchain(name, Some(triple))),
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
        command.args(&self.arguments).arg(object);
        if !sources.is_empty() {
            command.arg("-O2").args(sources);
            if !msvc {
                command.arg("-lm");
            }
            if self.system == System::Windows && !msvc {
                command.arg("-lws2_32"); // be:net; with clang, std/net.c says it
            } else if self.system == System::Linux {
                command.arg("-pthread"); // be:net, before glibc 2.34
            }
        }
        // the same main stack as on the other systems
        if self.system == System::Windows {
            if msvc {
                command.arg("-Wl,/STACK:8388608");
            } else {
                command.args(["-Wl,--stack,8388608", "-static"]);
            }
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
