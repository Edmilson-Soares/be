//! Linux and macOS: each stack has a guard below, which catches the overflow.

use super::{OVERFLOW, STACK_BYTES};
use crate::runtime::task::{self, Task};
use std::arch::naked_asm;
use std::ffi::{c_int, c_void};
use std::ptr::{addr_of_mut, null_mut};

const GUARD_BYTES: usize = 64 * 1024;
const ALL_BYTES: usize = STACK_BYTES + GUARD_BYTES;

pub struct Stack {
    /// While another task runs: what `switch_stack` keeps is there.
    pointer: *mut u64,
    base: *mut u8,
}

impl Stack {
    pub const NONE: Stack = Stack { pointer: null_mut(), base: null_mut() };

    pub unsafe fn new() -> Option<Stack> {
        let (access, kind) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON);
        let base = libc::mmap(null_mut(), ALL_BYTES, access, kind, -1, 0);
        // without the guard an overflow would corrupt memory: the task does not start
        if base == libc::MAP_FAILED || libc::mprotect(base, GUARD_BYTES, libc::PROT_NONE) != 0 {
            return None;
        }
        let base: *mut u8 = base.cast();
        Some(Stack { pointer: first(base.add(ALL_BYTES).cast()), base })
    }

    pub unsafe fn free(&mut self) {
        libc::munmap(self.base.cast(), ALL_BYTES);
    }
}

pub unsafe fn switch(from: *mut Stack, to: *const Stack) {
    switch_stack(&raw mut (*from).pointer, (*to).pointer);
}

/// Keeps in the stack of this task the registers that a function cannot change, and takes those of the other.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "C" fn switch_stack(from: *mut *mut u64, to: *mut u64) {
    naked_asm!(
        "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15",
        "sub rsp, 8", "stmxcsr [rsp]", "fnstcw [rsp + 4]",
        "mov [rdi], rsp", "mov rsp, rsi",
        "ldmxcsr [rsp]", "fldcw [rsp + 4]", "add rsp, 8",
        "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp", "ret",
    )
}

/// The control of floating point, six registers, where to return, and what a call would have left.
#[cfg(target_arch = "x86_64")]
unsafe fn first(top: *mut u64) -> *mut u64 {
    let at = top.sub(9);
    at.write_bytes(0, 9);
    std::arch::asm!("stmxcsr [{0}]", "fnstcw [{0} + 4]", in(reg) at);
    *at.add(7) = task::body as *const () as u64;
    at
}

#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
unsafe extern "C" fn switch_stack(from: *mut *mut u64, to: *mut u64) {
    naked_asm!(
        "sub sp, sp, #160",
        "stp x19, x20, [sp, #0]", "stp x21, x22, [sp, #16]", "stp x23, x24, [sp, #32]", "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]", "stp x29, x30, [sp, #80]",
        "stp d8, d9, [sp, #96]", "stp d10, d11, [sp, #112]", "stp d12, d13, [sp, #128]", "stp d14, d15, [sp, #144]",
        "mov x9, sp", "str x9, [x0]", "mov sp, x1",
        "ldp x19, x20, [sp, #0]", "ldp x21, x22, [sp, #16]", "ldp x23, x24, [sp, #32]", "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]", "ldp x29, x30, [sp, #80]",
        "ldp d8, d9, [sp, #96]", "ldp d10, d11, [sp, #112]", "ldp d12, d13, [sp, #128]", "ldp d14, d15, [sp, #144]",
        "add sp, sp, #160", "ret",
    )
}

#[cfg(target_arch = "aarch64")]
unsafe fn first(top: *mut u64) -> *mut u64 {
    let at = top.sub(20);
    at.write_bytes(0, 20);
    *at.add(11) = task::body as *const () as u64;
    at
}

/// 32 bits, as a Raspberry Pi. Sixteen words of floating point, one that only keeps the alignment to 8 bytes,
/// eight registers, and where to go on.
#[cfg(target_arch = "arm")]
#[unsafe(naked)]
unsafe extern "C" fn switch_stack(from: *mut *mut u64, to: *mut u64) {
    naked_asm!(
        "push {{r4-r11, lr}}", "sub sp, sp, #4", "vpush {{d8-d15}}",
        "str sp, [r0]", "mov sp, r1",
        "vpop {{d8-d15}}", "add sp, sp, #4", "pop {{r4-r11, pc}}",
    )
}

#[cfg(target_arch = "arm")]
unsafe fn first(top: *mut u64) -> *mut u64 {
    let at = top.sub(13);
    at.write_bytes(0, 13);
    *at.cast::<u32>().add(25) = task::body as *const () as u32;
    at
}

unsafe extern "C" fn fault(signal: c_int, info: *mut libc::siginfo_t, _context: *mut c_void) {
    let at = (*info).si_addr() as usize;
    let mut t = task::all();
    while !t.is_null() {
        let guard = (*t).stack.base as usize;
        if (guard..guard + GUARD_BYTES).contains(&at) {
            libc::write(2, OVERFLOW.as_ptr().cast(), OVERFLOW.len());
            libc::_exit(1);
        }
        t = (*t).later;
    }
    // another fault: it happens again, and ends the program as before
    libc::signal(signal, libc::SIG_DFL);
}

/// The signal runs on a stack of its own: the one of the task has no room.
pub unsafe fn watch_stacks(_main: *mut Task) {
    const SIZE: usize = 64 * 1024;
    static mut STACK: [u8; SIZE] = [0; SIZE];
    let mut other: libc::stack_t = std::mem::zeroed();
    other.ss_sp = addr_of_mut!(STACK).cast();
    other.ss_size = SIZE;
    libc::sigaltstack(&other, null_mut());
    let mut action: libc::sigaction = std::mem::zeroed();
    action.sa_sigaction = fault as *const () as usize;
    action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
    libc::sigemptyset(&mut action.sa_mask);
    libc::sigaction(libc::SIGSEGV, &action, null_mut());
    libc::sigaction(libc::SIGBUS, &action, null_mut());
}
