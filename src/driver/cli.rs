//! Command-line interface.

use super::*;
use crate::frontend::modules::{Start, TEST_FILE};
use std::path::PathBuf;
use std::process::ExitCode;

/// The tag of a release is `v` and this; also in Cargo.toml and Cargo.lock.
const VERSION: &str = "0.5.0-beta.3";

const USAGE: &str = "\
be - experimental compiler (Rust + Inkwell + LLVM)

USAGE:
    be new   <name>                         create a project in a new folder
    be init                                 create a project in this folder
                                            (--lib, in both: a library, with exports and no main)
    be add <source>...                      add packages to the project (also: be get)
    be remove <name>...                     remove packages from the project
    be install [--frozen]                   install the packages of be.toml (--frozen: be.lock must not change)
    be update [name]...                     move to the latest versions that be.toml allows
    be list                                 the packages of the project
    be check <file.bex>                     type-check only
    be build <file.bex> [-o out] [options]  compile to a native executable
    be run   <file.bex> [options] [-- args] build, run, exit with the program's exit code
    be jit   <file.bex> [options] [-- args] run main() through the LLVM JIT
    be test [path]... [-t text] [--timeout 30s]
                                            run the functions test_* of the files *.test.bex
    be --version                            print the version

Inside a project (a folder with be.toml) the file can be omitted: `be run`, `be build`, `be check`.
A program starts in `fn main()`.

PACKAGES (be add):
    user/repo                  GitHub; also gitlab:, bitbucket: and codeberg:
    user/repo@^1.2.0           the highest tag v1.2.3 in the range (^ ~ 1.x \">=1.0.0 <2.0.0\")
    user/repo#main             a branch, a tag or a commit
    https://host/repo.git      any git repository (https, ssh, git@host:user/repo.git)
    https://host/pkg.tar.gz    an archive
    ./folder                   a local folder, used in place
    name@<source>              another name for the imports

OPTIONS:
    -O0 | -O1 | -O2 | -O3      LLVM optimisation level (default -O0)
    --target <system>          with build: compile for another system or processor (see TARGETS)
    --emit <what>              tokens | ast | be-ir | llvm-ir | asm | obj | exe (default exe)
    --json                     with check: the error as one line of JSON in stdout, for editors
    --stdin                    with check: the text of <file> comes from stdin (it may not be saved yet)
    --lib                      with check: the file is a module or a library, without main
    --stats                    print BÊ IR / LLVM IR metrics, pass statistics and phase times (stderr)
PASSES (default: BÊ optimiser + SSA, i.e. fold/forward/DCE, then pruned mem2reg):
    --gvn                      also run global value numbering (optional)
    --sccp                     also run sparse conditional constant propagation (optional)
    --no-ssa                   keep variables in slots (diagnostics / comparison, not recommended)
    --no-opt                   no BÊ passes at all (implies --no-ssa): lowering goes straight to LLVM
    --be-opt, --ssa           explicit forms of the default; they override --no-opt / --no-ssa
                               (--gvn and --sccp need SSA)
    -o <path>                  output file (text outputs go to stdout without it)

TARGETS (be build --target):
    x86_64-unknown-linux-musl  or linux-x86_64       static: it runs on any Linux
    aarch64-unknown-linux-musl or linux-arm64
    x86_64-unknown-linux-gnu   or linux-x86_64-gnu   with the C library of the system
    aarch64-unknown-linux-gnu  or linux-arm64-gnu
    x86_64-apple-darwin        or macos-x86_64
    aarch64-apple-darwin       or macos-arm64
    x86_64-pc-windows-gnu      or windows-x86_64

The C compiler that links the programs is the first of cc, clang and gcc, or the one in BE_CC.
For another system it is the cross compiler of GCC (such as x86_64-w64-mingw32-gcc), or zig.
";

struct Opts {
    cmd: String,
    input: PathBuf,
    output: Option<PathBuf>,
    target: Option<&'static target::Target>,
    opt: u8,
    emit: String,
    passes: Passes,
    stats: bool,
    /// A library has no `main`: it can only be checked.
    library: bool,
    json: bool,
    types: bool,
    stdin: bool,
    /// For `be test`: the function that takes the place of `main`.
    test: Option<String>,
    /// For the program: what comes after `--`.
    args: Vec<String>,
}

fn parse_args(args: &[String]) -> Result<Opts, String> {
    let mut it = args.iter();
    let cmd = it.next().ok_or("missing command")?.clone();
    if !["check", "build", "run", "jit"].contains(&cmd.as_str()) {
        return Err(format!("unknown command `{cmd}`"));
    }
    let (mut input, mut output, mut opt, mut emit) = (None, None, 0u8, "exe".to_string());
    let (mut be_opt, mut ssa, mut gvn, mut sccp, mut stats) = (false, false, false, false, false);
    let (mut no_opt, mut no_ssa) = (false, false);
    let mut target = None;
    let (mut library, mut json, mut types, mut stdin, mut test, mut program_args) = (false, false, false, false, None, Vec::new());
    while let Some(a) = it.next() {
        match a.as_str() {
            "-O0" => opt = 0,
            "-O1" => opt = 1,
            "-O2" => opt = 2,
            "-O3" => opt = 3,
            "--be-opt" => be_opt = true,
            "--ssa" => ssa = true,
            "--gvn" => gvn = true,
            "--sccp" => sccp = true,
            "--no-ssa" => no_ssa = true,
            "--no-opt" => no_opt = true,
            "--stats" => stats = true,
            "--test" if cmd == "jit" => test = Some(it.next().ok_or("`--test` needs a name")?.clone()),
            "--json" | "--types" | "--stdin" | "--lib" if cmd != "check" => return Err(format!("`{a}` is only for `be check`")),
            "--json" => json = true,
            "--types" => types = true,
            "--stdin" => stdin = true,
            "--lib" => library = true,
            "--" if cmd == "run" || cmd == "jit" => program_args = it.by_ref().cloned().collect(),
            "--target" if cmd != "build" => return Err("`--target` is only for `be build`".into()),
            "--target" => target = Some(target::parse(it.next().ok_or("`--target` needs a value")?)?),
            "-o" => output = Some(PathBuf::from(it.next().ok_or("`-o` needs a path")?)),
            "--emit" => emit = it.next().ok_or("`--emit` needs a value")?.clone(),
            s if s.starts_with('-') => return Err(format!("unknown option `{s}`")),
            s => input = Some(PathBuf::from(s)),
        }
    }
    let input = match input {
        Some(path) => path,
        None => {
            let here = std::env::current_dir().map_err(|e| e.to_string())?;
            let project = project::find(&here)?.ok_or("missing input file, and this is not a project (no be.toml)")?;
            library |= project.is_library();
            if library && cmd != "check" {
                return Err(format!("'{}' is a library: it has nothing to run (use `be check`)", project.name));
            }
            if cmd == "build" && emit == "exe" && output.is_none() {
                let executable = project.executable(target);
                std::fs::create_dir_all(executable.parent().expect("a file in build/")).map_err(|e| e.to_string())?;
                output = Some(executable);
            }
            // shorter paths in the messages
            project.entry.strip_prefix(&here).map(PathBuf::from).unwrap_or(project.entry)
        }
    };
    if (be_opt && no_opt) || (ssa && no_ssa) {
        return Err("contradictory pass options (--be-opt/--ssa versus --no-opt/--no-ssa)".into());
    }
    let passes = Passes {
        opt: be_opt || !no_opt,
        ssa: ssa || (!no_ssa && !no_opt),
        gvn,
        sccp,
    };
    Ok(Opts { cmd, input, output, target, opt, emit, passes, stats, library, json, types, stdin, test, args: program_args })
}

pub fn run(args: Vec<String>) -> ExitCode {
    if args.first().is_some_and(|a| a == "-V" || a == "--version") {
        println!("be {VERSION}");
        return ExitCode::SUCCESS;
    }
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    // for editors: the text of the standard modules, with their comments
    if args[0] == "modules" {
        use crate::frontend::{modules::quoted, stdlib::MODULES};
        let all: Vec<String> = MODULES.iter().map(|m| format!("{}:{}", quoted(m.name), quoted(m.source))).collect();
        println!("{{{}}}", all.join(","));
        return ExitCode::SUCCESS;
    }
    if args[0] == "test" {
        return match tests::run(&args[1..]) {
            Ok(passed) => ExitCode::from(u8::from(!passed)),
            Err(e) => {
                eprintln!("be: {e}");
                ExitCode::from(2)
            }
        };
    }
    const PROJECT: [&str; 11] = ["new", "init", "add", "get", "remove", "rm", "install", "i", "update", "up", "list"];
    if PROJECT.contains(&args[0].as_str()) || args[0] == "ls" {
        let result = match (args[0].as_str(), &args[1..]) {
            ("new", [name]) => project::create(name, false),
            ("new", [lib, name]) | ("new", [name, lib]) if lib == "--lib" => project::create(name, true),
            ("init", []) => project::init(false),
            ("init", [lib]) if lib == "--lib" => project::init(true),
            ("new", _) => Err("usage: be new <name> [--lib]".into()),
            ("init", _) => Err("usage: be init [--lib] (in the folder of the project)".into()),
            ("add" | "get", packages) => packages::add(packages),
            ("remove" | "rm", names) => packages::remove(names),
            ("install" | "i", options) => packages::install(options),
            ("update" | "up", names) => packages::update(names),
            (_, options) => packages::list(options),
        };
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("be: {e}");
                ExitCode::from(1)
            }
        };
    }
    let opts = match parse_args(&args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("be: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match execute(&opts) {
        Ok(code) => ExitCode::from(code),
        Err(msg) => {
            eprint!("{msg}");
            if !msg.ends_with('\n') {
                eprintln!();
            }
            ExitCode::from(1)
        }
    }
}

fn emit_text(opts: &Opts, text: String) -> Result<u8, String> {
    match &opts.output {
        Some(p) => std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))?,
        None => print!("{text}"),
    }
    Ok(0)
}

fn execute(opts: &Opts) -> Result<u8, String> {
    let file = opts.input.display().to_string();
    let src = if opts.stdin { std::io::read_to_string(std::io::stdin()) } else { std::fs::read_to_string(&opts.input) };
    let src = src.map_err(|e| format!("{file}: {e}"))?;
    let name = file.clone();

    // the entry file only: nothing is checked and the imports are not read
    if opts.emit == "tokens" || opts.emit == "ast" {
        let text = crate::frontend::on_large_stack(|| {
            let tokens = crate::frontend::lexer::lex(&src)?;
            if opts.emit == "tokens" {
                return Ok(format!("{tokens:#?}\n"));
            }
            crate::frontend::parser::parse(tokens).map(|program| format!("{program:#?}\n"))
        });
        return emit_text(opts, text.map_err(|d: crate::diag::Diagnostic| d.render(&name, &src))?);
    }
    let start = match &opts.test {
        Some(name) => Start::Test(name),
        None if opts.cmd == "check" && file.ends_with(TEST_FILE) => Start::Tests,
        None if opts.library => Start::Library,
        None => Start::Main,
    };
    if opts.json {
        let (report, types) = crate::frontend::diagnose(&src, &file, start);
        if let Some(report) = &report {
            println!("{}", report.json());
        }
        if opts.types {
            println!("{types}");
        }
        return Ok(report.is_some() as u8);
    }
    let triple = opts.target.filter(|t| !t.is_host()).map(|t| t.triple);
    let t0 = std::time::Instant::now();
    let (mut module, nfunctions) = crate::frontend::compile_file(&src, &name, start)?;
    let t_front = t0.elapsed();
    let before = crate::ir::metrics::Metrics::of(&module);
    let mut t_opt = None;
    let mut report = PassReport::default();
    if opts.passes != Passes::NONE {
        let t = std::time::Instant::now();
        report = run_passes(&mut module, &opts.passes)?;
        t_opt = Some(t.elapsed());
    }
    if opts.stats {
        eprintln!("[stats] be-ir lowered  : {before}");
        if let (Some(st), Some(m)) = (&report.opt_slots, &report.after_opt) {
            eprintln!("[stats] be-opt passes  : {st:?}");
            eprintln!("[stats] be-ir optimised: {m}");
        }
        if let (Some(st), Some(m)) = (&report.ssa, &report.after_ssa) {
            eprintln!("[stats] ssa (mem2reg)   : {st:?}");
            eprintln!("[stats] be-ir ssa      : {m}");
        }
        if let Some(st) = &report.opt_ssa {
            eprintln!("[stats] be-opt on ssa  : {st:?}");
        }
        if let (Some(st), Some(m)) = (&report.sccp, &report.after_sccp) {
            eprintln!("[stats] sccp            : {st:?}");
            eprintln!("[stats] be-ir sccp     : {m}");
        }
        if let (Some(st), Some(m)) = (&report.gvn, &report.after_gvn) {
            eprintln!("[stats] gvn             : {st:?}");
            eprintln!("[stats] be-ir gvn      : {m}");
        }
        if opts.passes != Passes::NONE {
            eprintln!("[stats] be-ir final    : {}", crate::ir::metrics::Metrics::of(&module));
        }
        let t = std::time::Instant::now();
        let lm = with_llvm_for(&module, opts.opt, triple, |m, _| Ok(llvm::llvm_metrics(m)))?;
        let t_llvm = t.elapsed();
        eprintln!("[stats] llvm-ir -O{}     : {lm}", opts.opt);
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
        eprintln!(
            "[stats] time (ms)       : frontend={:.2} be-passes={} llvm(gen+passes)={:.2}",
            ms(t_front),
            t_opt.map_or("-".to_string(), |d| format!("{:.2}", ms(d))),
            ms(t_llvm)
        );
    }

    match (opts.cmd.as_str(), opts.emit.as_str()) {
        ("check", _) => {
            eprintln!("ok: {nfunctions} function(s) checked");
            Ok(0)
        }
        (_, "be-ir") => emit_text(opts, module.to_string()),
        (_, "llvm-ir") => emit_text(opts, llvm_ir_text_for(&module, opts.opt, triple)?),
        (_, "asm") | (_, "obj") => {
            let ext = if opts.emit == "asm" { "s" } else { "o" };
            let out = opts.output.clone().unwrap_or_else(|| opts.input.with_extension(ext));
            with_llvm_for(&module, opts.opt, triple, |m, mc| {
                if ext == "s" { llvm::write_asm(m, mc, &out) } else { llvm::write_object(m, mc, &out) }
            })?;
            eprintln!("wrote {}", out.display());
            Ok(0)
        }
        ("jit", _) => {
            // `be test` already built them
            let libraries = native::load(&module, &opts.input, opts.test.is_some())?;
            let run = || with_llvm(&module, opts.opt, |m, _| llvm::jit_main_with(m, opts.opt, libraries.as_ref()));
            let code = crate::frontend::runtime::with_program_args(&opts.args, run)?;
            if opts.test.is_none() {
                eprintln!("[be] jit: main returned {code}");
            }
            Ok((code & 0xff) as u8)
        }
        ("build", "exe") => {
            let out = executable_name_for(opts.output.clone().unwrap_or_else(|| opts.input.with_extension("")), opts.target);
            build_executable_for(&module, opts.opt, opts.target, Some(&opts.input), &out)?;
            eprintln!("wrote {}", out.display());
            Ok(0)
        }
        ("run", "exe") => {
            let dir = std::env::temp_dir().join(format!("be-run-{}", std::process::id()));
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let exe = dir.join(if cfg!(windows) { "a.exe" } else { "a.out" });
            let built = build_executable_for(&module, opts.opt, None, Some(&opts.input), &exe);
            let status = built.and_then(|_| Command::new(&exe).args(&opts.args).status().map_err(|e| e.to_string()));
            let _ = std::fs::remove_dir_all(&dir);
            let status = status?;
            match (status.code(), crash(&status)) {
                (Some(c), None) => {
                    eprintln!("[be] exit code: {c}");
                    Ok(c as u8)
                }
                (_, why) => Err(format!("program terminated by the system: {}", why.unwrap_or_default())),
            }
        }
        (cmd, emit) => Err(format!("unsupported combination: `{cmd}` with `--emit {emit}`")),
    }
}
