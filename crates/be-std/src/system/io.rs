//! `be:io`: files, folders, paths, the environment and processes.

use super::{name, path_text, reason};
use crate::buffer::Buffer;
use crate::global::Global;
use crate::runtime::output::{be_flush, Stream};
use crate::runtime::text::{bytes, Str};
use std::ffi::{c_int, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

static TEXT: Global<Buffer> = Global::new(Buffer::new());
static PROBLEM: Global<Buffer> = Global::new(Buffer::new());
static STDERR: Global<Buffer> = Global::new(Buffer::new());
/// The lines of a file, the names in a folder or the arguments of the program.
static ITEMS: Global<Vec<Buffer>> = Global::new(Vec::new());

#[no_mangle]
pub unsafe extern "C" fn be_io_text() -> Str {
    TEXT.get().pointer()
}
#[no_mangle]
pub unsafe extern "C" fn be_io_problem() -> Str {
    PROBLEM.get().pointer()
}
#[no_mangle]
pub unsafe extern "C" fn be_io_stderr() -> Str {
    STDERR.get().pointer()
}
#[no_mangle]
pub unsafe extern "C" fn be_io_item_count() -> i64 {
    ITEMS.get().len() as i64
}
#[no_mangle]
pub unsafe extern "C" fn be_io_item(i: i64) -> Str {
    ITEMS.get()[i as usize].pointer()
}

/// What to tell the program: `<path>: <why>`.
struct Problem(Vec<u8>);
type Done<T = ()> = Result<T, Problem>;

fn problem(path: &[u8], why: impl AsRef<[u8]>) -> Problem {
    Problem([path, b": ", why.as_ref()].concat())
}

trait At<T> {
    fn at(self, path: &[u8]) -> Done<T>;
}
impl<T> At<T> for io::Result<T> {
    fn at(self, path: &[u8]) -> Done<T> {
        self.map_err(|e| problem(path, reason(&e)))
    }
}

/// 1, or 0 and the problem.
fn tell(done: Done) -> i64 {
    match done {
        Ok(()) => 1,
        Err(Problem(text)) => {
            unsafe { PROBLEM.get() }.set(text);
            0
        }
    }
}

fn set_text(text: impl AsRef<[u8]>) {
    unsafe { TEXT.get() }.set(text);
}

fn path(text: &[u8]) -> PathBuf {
    name(text).into()
}

// ---- files and folders ----

/// Of the last `be_io_kind`: the size and when it changed.
static FOUND: Global<(i64, i64)> = Global::new((0, 0));
#[no_mangle]
pub unsafe extern "C" fn be_io_size() -> i64 {
    FOUND.get().0
}
#[no_mangle]
pub unsafe extern "C" fn be_io_modified() -> i64 {
    FOUND.get().1
}

/// 0 nothing, 1 file, 2 folder, 3 something else
#[no_mangle]
pub unsafe extern "C" fn be_io_kind(p: Str) -> i64 {
    let p = bytes(p);
    match fs::metadata(path(p)).at(p) {
        Ok(m) => {
            let modified = m.modified().map_or(0, |t| match t.duration_since(UNIX_EPOCH) {
                Ok(d) => d.as_millis() as i64,
                Err(before) => -(before.duration().as_millis() as i64),
            });
            *FOUND.get() = (m.len() as i64, modified);
            if m.is_dir() { 2 } else if m.is_file() { 1 } else { 3 }
        }
        Err(e) => tell(Err(e)),
    }
}

fn read(p: &[u8], out: &mut Vec<u8>) -> Done {
    if path(p).is_dir() {
        return Err(problem(p, "is a folder"));
    }
    out.clear();
    File::open(path(p)).at(p)?.read_to_end(out).at(p)?;
    if out.contains(&0) {
        return Err(problem(p, "is not text: it has a zero byte"));
    }
    Ok(())
}
#[no_mangle]
pub unsafe extern "C" fn be_io_read(p: Str) -> i64 {
    tell(read(bytes(p), &mut TEXT.get().0))
}

/// The lines of what was read, without their endings.
#[no_mangle]
pub unsafe extern "C" fn be_io_split_lines() {
    let line = |l: &[u8]| {
        let l = l.strip_suffix(b"\n").map_or(l, |l| l.strip_suffix(b"\r").unwrap_or(l));
        Buffer(l.to_vec())
    };
    *ITEMS.get() = TEXT.get().0.split_inclusive(|c| *c == b'\n').map(line).collect();
}

fn write(p: &[u8], data: &[u8], append: bool) -> Done {
    let mut options = OpenOptions::new();
    options.create(true).append(append).write(true).truncate(!append);
    options.open(path(p)).and_then(|mut f| f.write_all(data)).at(p)
}
#[no_mangle]
pub unsafe extern "C" fn be_io_write(p: Str, data: Str, append: i64) -> i64 {
    tell(write(bytes(p), bytes(data), append != 0))
}

/// What was written to the file, or the names in the folder, are on the disk when it returns.
fn sync(p: &[u8]) -> Done {
    #[cfg(windows)]
    {
        if path(p).is_dir() {
            return Ok(()); // the system does it by itself for the names
        }
        OpenOptions::new().write(true).open(path(p)).and_then(|f| f.sync_all()).at(p)
    }
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let f = File::open(path(p)).at(p)?;
        // on macOS, fsync leaves the data in the memory of the disk; not every file system has the other
        #[cfg(target_vendor = "apple")]
        if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_FULLFSYNC) } == 0 {
            return Ok(());
        }
        if unsafe { libc::fsync(f.as_raw_fd()) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // some file systems do not do it for folders
        if e.raw_os_error() == Some(libc::EINVAL) && path(p).is_dir() { Ok(()) } else { Err(e).at(p) }
    }
}
#[no_mangle]
pub unsafe extern "C" fn be_io_fsync(p: Str) -> i64 {
    tell(sync(bytes(p)))
}

/// The file has the old text or the new one, never a part: also if the power goes.
fn write_atomic(p: &[u8], data: &[u8]) -> Done {
    static COUNT: Global<u32> = Global::new(0);
    let start = p.iter().rposition(|c| is_slash(*c) || (cfg!(windows) && *c == b':')).map_or(0, |n| n + 1);
    let (folder, file) = p.split_at(start);
    if file.is_empty() {
        return Err(problem(if p.is_empty() { b"''" } else { p }, "is not the name of a file"));
    }
    if path(p).is_dir() {
        return Err(io::Error::from_raw_os_error(libc::EISDIR)).at(p);
    }
    let count = unsafe { COUNT.get() };
    *count += 1;
    // in the same folder, or the rename would be a copy
    let temporary = [folder, b".", file, format!(".{}-{count}.tmp", std::process::id()).as_bytes()].concat();
    let replace = || {
        write(&temporary, data, false)?;
        #[cfg(unix)]
        if let Ok(old) = fs::metadata(path(p)) {
            let _ = fs::set_permissions(path(&temporary), old.permissions());
        }
        sync(&temporary)?;
        fs::rename(path(&temporary), path(p)).at(p)
    };
    if let Err(e) = replace() {
        let _ = fs::remove_file(path(&temporary));
        return Err(e);
    }
    sync(if folder.is_empty() { b"." } else { folder })
}
#[no_mangle]
pub unsafe extern "C" fn be_io_write_atomic(p: Str, data: Str) -> i64 {
    tell(write_atomic(bytes(p), bytes(data)))
}

fn names(p: &[u8]) -> Done<Vec<Vec<u8>>> {
    let entries = fs::read_dir(path(p)).at(p)?;
    let mut names = entries.map(|e| Ok(path_text(e.at(p)?.file_name()))).collect::<Done<Vec<_>>>()?;
    names.sort();
    Ok(names)
}
#[no_mangle]
pub unsafe extern "C" fn be_io_list(p: Str) -> i64 {
    ITEMS.get().clear();
    tell(names(bytes(p)).map(|names| ITEMS.get().extend(names.into_iter().map(Buffer))))
}

fn make_folders(p: &[u8]) -> Done {
    if p.is_empty() {
        return Err(problem(b"''", "is not a name"));
    }
    for end in (root_length(p) + 1).min(p.len())..=p.len() {
        if end < p.len() && !is_slash(p[end]) {
            continue;
        }
        let part = path(&p[..end]);
        let made = fs::create_dir(&part);
        if !part.is_dir() {
            made.at(&p[..end])?;
        }
    }
    Ok(())
}
#[no_mangle]
pub unsafe extern "C" fn be_io_mkdir(p: Str) -> i64 {
    tell(make_folders(bytes(p)))
}

/// A link to a folder is not one: it is removed without entering it.
fn is_own_folder(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}
fn remove(p: &[u8]) -> Done {
    let target = path(p);
    if is_own_folder(&target) {
        return fs::remove_dir(target).at(p);
    }
    let removed = fs::remove_file(&target);
    #[cfg(windows)] // there a link to a folder is removed as a folder
    let removed = removed.or_else(|e| fs::remove_dir(&target).map_err(|_| e));
    removed.at(p)
}
#[no_mangle]
pub unsafe extern "C" fn be_io_remove(p: Str) -> i64 {
    tell(remove(bytes(p)))
}

fn remove_all(p: &[u8]) -> Done {
    if is_own_folder(&path(p)) {
        for name in names(p)? {
            remove_all(&[p, b"/", &name].concat())?;
        }
    }
    remove(p)
}
#[no_mangle]
pub unsafe extern "C" fn be_io_remove_all(p: Str) -> i64 {
    tell(remove_all(bytes(p)))
}

fn copy(from: &[u8], to: &[u8]) -> Done {
    let (source, target) = (path(from), path(to));
    if source.is_dir() {
        return Err(problem(from, "is a folder"));
    }
    let input = File::open(&source).at(from)?;
    if let (Ok(a), Ok(b)) = (fs::canonicalize(&source), fs::canonicalize(&target)) {
        if a == b || same_file(&a, &b) {
            return Err(problem(to, "is the same file"));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mode = input.metadata().at(from)?.permissions().mode() & 0o777;
        let mut output = OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(&target).at(to)?;
        io::copy(&mut &input, &mut output).at(to)?;
    }
    #[cfg(windows)]
    {
        drop(input);
        fs::copy(&source, &target).at(from)?;
    }
    Ok(())
}
/// Two names of one file.
fn same_file(_a: &Path, _b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let id = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
        id(_a).is_some() && id(_a) == id(_b)
    }
    #[cfg(not(unix))]
    false
}
#[no_mangle]
pub unsafe extern "C" fn be_io_copy(from: Str, to: Str) -> i64 {
    tell(copy(bytes(from), bytes(to)))
}

#[no_mangle]
pub unsafe extern "C" fn be_io_move(from: Str, to: Str) -> i64 {
    let (from, to) = (bytes(from), bytes(to));
    tell(match fs::rename(path(from), path(to)) {
        // another disk: only for files
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices && path(from).is_file() => copy(from, to).and_then(|_| remove(from)),
        moved => moved.at(from),
    })
}

// ---- paths ----

fn is_slash(c: u8) -> bool {
    c == b'/' || (cfg!(windows) && c == b'\\')
}
/// "/", "C:/" or nothing
fn root_length(p: &[u8]) -> usize {
    let slash = |i: usize| p.get(i).is_some_and(|c| is_slash(*c));
    if cfg!(windows) && p.len() > 1 && p[0].is_ascii_alphabetic() && p[1] == b':' {
        return if slash(2) { 3 } else { 2 };
    }
    slash(0).into()
}

/// Resolves "." and ".." by name, and writes "/".
#[no_mangle]
pub unsafe extern "C" fn be_io_normalize(p: Str) {
    let p = bytes(p);
    let (root, rest) = p.split_at(root_length(p));
    let absolute = root.last().is_some_and(|c| is_slash(*c));
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in rest.split(|c| is_slash(*c)) {
        match part {
            b"" | b"." => {}
            b".." if parts.last().is_some_and(|last| *last != b"..") => drop(parts.pop()),
            b".." if absolute => {}
            _ => parts.push(part),
        }
    }
    let mut out: Vec<u8> = root.iter().map(|c| if is_slash(*c) { b'/' } else { *c }).collect();
    out.extend(parts.join(&b'/'));
    set_text(if out.is_empty() { b"." } else { &out[..] });
}

#[no_mangle]
pub unsafe extern "C" fn be_io_is_absolute(p: Str) -> i64 {
    let p = bytes(p);
    p[..root_length(p)].last().is_some_and(|c| is_slash(*c)).into()
}

/// What comes before the last part, with its slashes, and the last part without those after it.
fn split(p: &[u8]) -> (&[u8], &[u8]) {
    let root = root_length(p);
    let end = p[root..].iter().rposition(|c| !is_slash(*c)).map_or(root, |n| root + n + 1);
    let start = p[root..end].iter().rposition(|c| is_slash(*c)).map_or(root, |n| root + n + 1);
    (&p[..start], &p[start..end])
}
#[no_mangle]
pub unsafe extern "C" fn be_io_dirname(p: Str) {
    let before = split(bytes(p)).0;
    let root = root_length(before);
    let end = before[root..].iter().rposition(|c| !is_slash(*c)).map_or(root, |n| root + n + 1);
    set_text(if end == 0 { b"." } else { &before[..end] });
}
#[no_mangle]
pub unsafe extern "C" fn be_io_basename(p: Str) {
    set_text(split(bytes(p)).1);
}
/// With the dot; a name like ".profile" has none.
#[no_mangle]
pub unsafe extern "C" fn be_io_extname(p: Str) {
    let last = split(bytes(p)).1;
    let dot = last.iter().rposition(|c| *c == b'.').filter(|dot| *dot > 0 && last != b"..");
    set_text(dot.map_or(&b""[..], |dot| &last[dot..]));
}

#[no_mangle]
pub unsafe extern "C" fn be_io_cwd() {
    set_text(std::env::current_dir().map_or(b".".to_vec(), path_text));
}
#[no_mangle]
pub unsafe extern "C" fn be_io_chdir(p: Str) -> i64 {
    tell(std::env::set_current_dir(path(bytes(p))).at(bytes(p)))
}
#[no_mangle]
pub unsafe extern "C" fn be_io_temp_dir() {
    let folder = match std::env::var_os("TMPDIR") {
        _ if cfg!(windows) => std::env::temp_dir().into(),
        Some(folder) if !folder.is_empty() => folder,
        _ => OsString::from("/tmp"),
    };
    let text = path_text(folder);
    let root = root_length(&text);
    let end = text[root..].iter().rposition(|c| *c != b'/').map_or(root, |n| root + n + 1);
    set_text(&text[..end]);
}
#[no_mangle]
pub unsafe extern "C" fn be_io_real(p: Str) -> i64 {
    tell(fs::canonicalize(path(bytes(p))).at(bytes(p)).map(|real| {
        let text = path_text(real);
        // what Windows puts before the drive, and few programs accept
        let plain = text.strip_prefix(b"//?/").filter(|t| cfg!(windows) && t.get(1) == Some(&b':'));
        set_text(plain.unwrap_or(&text));
    }))
}

// ---- the program and the environment ----

/// 1 if it exists, and its value is the text.
#[no_mangle]
pub unsafe extern "C" fn be_io_env(key: Str) -> i64 {
    let key = bytes(key);
    // the system has no names with these
    let value = if key.is_empty() || key.contains(&b'=') { None } else { std::env::var_os(name(key)) };
    let found = value.is_some();
    #[cfg(unix)]
    set_text(value.map(path_text).unwrap_or_default());
    #[cfg(not(unix))]
    set_text(value.unwrap_or_default().to_string_lossy().as_bytes());
    found.into()
}
#[no_mangle]
pub unsafe extern "C" fn be_io_set_env(key: Str, value: Str) {
    let key = bytes(key);
    if !key.is_empty() && !key.contains(&b'=') {
        std::env::set_var(name(key), name(bytes(value)));
    }
}

/// `be jit` gives the arguments after `--`: the others are its own.
static GIVEN_ARGS: Global<Option<Vec<OsString>>> = Global::new(None);
pub fn set_program_args(args: Option<Vec<OsString>>) {
    unsafe { *GIVEN_ARGS.get() = args }
}

/// Rust does not know them in a static program for Linux, whose `main` is not its own.
#[cfg(target_os = "linux")]
fn system_args() -> Vec<OsString> {
    let all = fs::read("/proc/self/cmdline").unwrap_or_default();
    let all = all.strip_suffix(b"\0").unwrap_or(&all);
    all.split(|c| *c == 0).skip(1).map(name).collect()
}
#[cfg(not(target_os = "linux"))]
fn system_args() -> Vec<OsString> {
    std::env::args_os().skip(1).collect()
}

#[no_mangle]
pub unsafe extern "C" fn be_io_args() {
    let args = GIVEN_ARGS.get().clone().unwrap_or_else(system_args);
    #[cfg(unix)]
    let text = |a: OsString| path_text(a);
    #[cfg(not(unix))]
    let text = |a: OsString| a.to_string_lossy().into_owned().into_bytes();
    *ITEMS.get() = args.into_iter().map(|a| Buffer(text(a))).collect();
}

#[no_mangle]
pub extern "C" fn be_io_pid() -> i64 {
    std::process::id().into()
}
#[no_mangle]
pub extern "C" fn be_io_cores() -> i64 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as i64)
}
#[no_mangle]
pub extern "C" fn be_io_os() -> Str {
    if cfg!(windows) { c"windows" } else if cfg!(target_os = "macos") { c"macos" } else { c"linux" }.as_ptr()
}
#[no_mangle]
pub extern "C" fn be_io_arch() -> Str {
    if cfg!(target_arch = "aarch64") { c"aarch64" } else { c"x86_64" }.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn be_io_read_line() -> i64 {
    extern "C" {
        fn getchar() -> c_int;
    }
    be_flush();
    let line = &mut TEXT.get().0;
    line.clear();
    loop {
        match getchar() {
            c if c < 0 && line.is_empty() => return 0,
            c if c < 0 || c == c_int::from(b'\n') => break,
            0 => {}
            c => line.push(c as u8),
        }
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    1
}
#[no_mangle]
pub unsafe extern "C" fn be_io_print(text: Str, to_error: i64) {
    let stream = if to_error != 0 { Stream::Error } else { Stream::Out };
    be_flush();
    stream.write(bytes(text));
    stream.flush();
}
#[no_mangle]
pub extern "C" fn be_io_exit(code: i64) {
    be_flush();
    unsafe { libc::exit((code & 255) as c_int) }
}

// ---- other programs: be_io_command, be_io_argument for each one, be_io_run ----

static COMMAND: Global<Vec<Vec<u8>>> = Global::new(Vec::new());
static EXIT_CODE: Global<i64> = Global::new(0);

#[no_mangle]
pub unsafe extern "C" fn be_io_command(program: Str) {
    COMMAND.get().clear();
    be_io_argument(program);
}
#[no_mangle]
pub unsafe extern "C" fn be_io_argument(text: Str) {
    COMMAND.get().push(bytes(text).to_vec());
}
#[no_mangle]
pub unsafe extern "C" fn be_io_exit_code() -> i64 {
    *EXIT_CODE.get()
}

fn run(command: &[Vec<u8>]) -> Done {
    let program = &command[0];
    let end = program.len().saturating_sub(4);
    if cfg!(windows) && [&b".bat"[..], b".cmd"].iter().any(|e| program[end..].eq_ignore_ascii_case(e)) {
        return Err(problem(program, "a batch file cannot receive arguments safely: run cmd with /c"));
    }
    let o = Command::new(name(program)).args(command[1..].iter().map(|a| name(a))).stdin(Stdio::inherit()).output().at(program)?;
    #[cfg(unix)]
    let signal = std::os::unix::process::ExitStatusExt::signal(&o.status);
    #[cfg(not(unix))]
    let signal = None;
    // as the shells do for a program that a signal ended
    let code = o.status.code().unwrap_or(128 + signal.unwrap_or(0));
    // what a program writes may not be text: the zero bytes are left out
    let text = |mut t: Vec<u8>| {
        t.retain(|c| *c != 0);
        t
    };
    unsafe {
        *EXIT_CODE.get() = code.into();
        STDERR.get().set(text(o.stderr));
    }
    set_text(text(o.stdout));
    Ok(())
}
#[no_mangle]
pub unsafe extern "C" fn be_io_run() -> i64 {
    be_flush();
    tell(run(COMMAND.get()))
}
