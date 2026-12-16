//! The blocks of memory of a program. They are all in a list: that is how whatever the tasks discarded
//! at the end of the program still held is reclaimed.

use super::output::{die, out_of_memory, Stream};
use super::{task, text};
use std::ptr::{null_mut, write_bytes};

/// 16 bytes, so as not to change the alignment.
struct Block {
    prior: *mut Block,
    later: *mut Block,
}
const HEADER: usize = size_of::<Block>();

static mut BLOCKS: *mut Block = null_mut();
/// Live values; with `BE_MEMCHECK` the total is shown at the end of the program.
static mut LIVE: i64 = 0;

unsafe fn link(b: *mut Block) {
    (*b).prior = null_mut();
    (*b).later = BLOCKS;
    if !BLOCKS.is_null() {
        (*BLOCKS).prior = b;
    }
    BLOCKS = b;
}

unsafe fn unlink(b: *mut Block) {
    let Block { prior, later } = b.read();
    if prior.is_null() {
        BLOCKS = later;
    } else {
        (*prior).later = later;
    }
    if !later.is_null() {
        (*later).prior = prior;
    }
}

/// Memory that is not a value of the program: it is not counted.
pub unsafe fn raw(size: usize) -> *mut u8 {
    let b: *mut Block = libc::malloc(HEADER + size).cast();
    if b.is_null() {
        out_of_memory();
    }
    link(b);
    b.add(1).cast()
}

pub unsafe fn raw_zeroed(size: usize) -> *mut u8 {
    let p = raw(size);
    write_bytes(p, 0, size);
    p
}

pub unsafe fn raw_resize<T>(p: *mut T, count: usize) -> *mut T {
    let Some(size) = count.checked_mul(size_of::<T>()).filter(|n| *n < isize::MAX as usize - HEADER) else { out_of_memory() };
    if p.is_null() {
        return raw(size).cast();
    }
    let b = p.cast::<Block>().sub(1);
    unlink(b);
    let moved: *mut Block = libc::realloc(b.cast(), HEADER + size).cast();
    if moved.is_null() {
        out_of_memory();
    }
    link(moved);
    moved.add(1).cast()
}

pub unsafe fn raw_free<T>(p: *mut T) {
    if !p.is_null() {
        let b = p.cast::<Block>().sub(1);
        unlink(b);
        libc::free(b.cast());
    }
}

/// A value of the program, which `drop_value` frees.
pub unsafe fn value(size: usize) -> *mut u8 {
    let p = raw(size);
    LIVE += 1;
    p
}

pub unsafe fn drop_value<T>(p: *mut T) {
    if !p.is_null() {
        LIVE -= 1;
        raw_free(p);
    }
}

/// A variable whose address is used.
#[no_mangle]
pub unsafe extern "C" fn be_cell_new() -> i64 {
    let c: *mut i64 = value(8).cast();
    *c = 0;
    c as i64
}
#[no_mangle]
pub unsafe extern "C" fn be_cell_drop(c: i64) {
    drop_value(c as *mut i64);
}

/// Copy of a copyable `T?`: a cell, or 0 for nil.
#[no_mangle]
pub unsafe extern "C" fn be_opt_copy(c: i64) -> i64 {
    if c == 0 {
        return 0;
    }
    let r = be_cell_new();
    *(r as *mut i64) = *(c as *const i64);
    r
}

/// A struct: a block of `n` fields of 8 bytes.
#[no_mangle]
pub unsafe extern "C" fn be_struct_new(n: i64) -> i64 {
    let size = n.max(1) as usize * 8;
    let p = value(size);
    write_bytes(p, 0, size);
    p as i64
}
#[no_mangle]
pub unsafe extern "C" fn be_struct_drop(p: i64) {
    drop_value(p as *mut u8);
}

/// `String(p)` of a `*u8` coming from C.
#[no_mangle]
pub unsafe extern "C" fn be_str_from_ptr(p: i64) -> text::Str {
    if p == 0 {
        die("nil pointer");
    }
    text::be_str_copy(p as text::Str)
}

/// The end of the main program.
#[no_mangle]
pub unsafe extern "C" fn be_mem_report() {
    let tasks = task::discard();
    let live = LIVE;
    let check = !libc::getenv(c"BE_MEMCHECK".as_ptr()).is_null();
    let report = |line: String| {
        Stream::Out.flush();
        Stream::Error.write(line);
    };
    if tasks > 0 {
        if check {
            report(format!("be: reclaimed {live} values of {tasks} discarded tasks\n"));
        }
        while !BLOCKS.is_null() {
            raw_free(BLOCKS.add(1));
        }
        LIVE = 0;
    }
    if check {
        let live = LIVE;
        report(format!("be: {live} strings live\n"));
    }
}
