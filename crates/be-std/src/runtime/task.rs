//! Tasks. They are cooperative and all run on the same thread, like the `fg` of Fogu: one runs until it
//! waits, for a channel, the time or the system. So there are no data races.

use super::memory::{raw, raw_free};
use super::output::{be_flush, die};
use super::system::{self, Stack};
use std::ptr::{addr_of_mut, null_mut};
use std::time::{Duration, Instant};

pub struct Task {
    pub stack: Stack,
    entry: Option<extern "C" fn(i64)>,
    argument: i64,
    next: *mut Task,
    /// All the live tasks.
    prior: *mut Task,
    pub later: *mut Task,
}

/// An operation that waits: a simple one or a `select`. It is in the stack of its task.
pub struct Op {
    task: *mut Task,
    pub fired: bool,
    /// Which of the things that it waits for happened.
    pub chosen: i64,
    /// The channel where it was sending was closed.
    pub closed: bool,
    pub received: i64,
}

impl Op {
    pub unsafe fn new() -> Op {
        Op { task: CURRENT, fired: false, chosen: 0, closed: false, received: 0 }
    }
}

pub struct Timer {
    deadline: i64,
    op: *mut Op,
    index: i64,
    next: *mut Timer,
}

impl Timer {
    pub const NONE: Timer = Timer { deadline: 0, op: null_mut(), index: 0, next: null_mut() };
}

static mut MAIN: Task = Task { stack: Stack::NONE, entry: None, argument: 0, next: null_mut(), prior: null_mut(), later: null_mut() };
static mut CURRENT: *mut Task = addr_of_mut!(MAIN);
static mut READY_FIRST: *mut Task = null_mut();
static mut READY_LAST: *mut Task = null_mut();
static mut FINISHED: *mut Task = null_mut();
static mut TIMERS: *mut Timer = null_mut();
static mut ALL: *mut Task = null_mut();
static mut STARTED: bool = false;

/// Has any task existed?
pub fn started() -> bool {
    unsafe { STARTED }
}

/// The tasks besides the main one, for the handler of stack overflows.
pub unsafe fn all() -> *mut Task {
    ALL
}

pub unsafe fn in_main() -> bool {
    CURRENT == addr_of_mut!(MAIN)
}

fn now() -> i64 {
    static mut START: Option<Instant> = None;
    let start = unsafe { *addr_of_mut!(START) };
    let start = start.unwrap_or_else(|| {
        let now = Instant::now();
        unsafe { START = Some(now) };
        now
    });
    start.elapsed().as_nanos() as i64
}

unsafe fn make_ready(t: *mut Task) {
    (*t).next = null_mut();
    if READY_LAST.is_null() {
        READY_FIRST = t;
    } else {
        (*READY_LAST).next = t;
    }
    READY_LAST = t;
}

pub unsafe fn wake(op: *mut Op, index: i64) {
    (*op).fired = true;
    (*op).chosen = index;
    make_ready((*op).task);
}

pub unsafe fn add_timer(t: *mut Timer, after: i64, op: *mut Op, index: i64) {
    t.write(Timer { deadline: now().saturating_add(after), op, index, next: TIMERS });
    TIMERS = t;
}

pub unsafe fn remove_timer(t: *mut Timer) {
    let mut place = addr_of_mut!(TIMERS);
    while !(*place).is_null() {
        if *place == t {
            *place = (*t).next;
            return;
        }
        place = &raw mut (**place).next;
    }
}

unsafe fn expire_timers() {
    let now = now();
    let mut t = TIMERS;
    while !t.is_null() {
        if !(*(*t).op).fired && (*t).deadline <= now {
            wake((*t).op, (*t).index);
        }
        t = (*t).next;
    }
}

unsafe fn next_deadline() -> Option<i64> {
    let mut next = None;
    let mut t = TIMERS;
    while !t.is_null() {
        if !(*(*t).op).fired {
            next = Some(next.map_or((*t).deadline, |n: i64| n.min((*t).deadline)));
        }
        t = (*t).next;
    }
    next
}

// ---- waiting for the system ----
// be:net says how to ask it (`set_poller`): the programs without network have nothing of it.

pub struct Poll {
    pub handle: i64,
    pub writing: bool,
    pub ready: bool,
}
/// Without a time, it waits for one to be ready.
pub type Poller = fn(&mut [Poll], Option<Duration>);

struct Wait {
    handle: i64,
    writing: bool,
    op: *mut Op,
    next: *mut Wait,
}
static mut WAITS: *mut Wait = null_mut();
static mut POLLER: Option<Poller> = None;

pub fn set_poller(p: Poller) {
    unsafe { POLLER = Some(p) }
}

/// Wakes the tasks whose handle is ready.
unsafe fn poll_system(time: Option<Duration>) {
    static mut ITEMS: Vec<Poll> = Vec::new();
    let items = &mut *addr_of_mut!(ITEMS);
    items.clear();
    let mut w = WAITS;
    while !w.is_null() {
        items.push(Poll { handle: (*w).handle, writing: (*w).writing, ready: false });
        w = (*w).next;
    }
    if let Some(poller) = POLLER {
        poller(items, time);
    }
    let mut w = WAITS;
    for item in items {
        if item.ready && !(*(*w).op).fired {
            wake((*w).op, 1);
        }
        w = (*w).next;
    }
}

/// The current task waits until the handle is ready: 1; 0 after `ms` (< 0: no limit); -1 if it was closed.
pub unsafe fn wait_system(handle: i64, writing: bool, ms: i64) -> i64 {
    let mut op = Op::new();
    let op = &raw mut op;
    let mut wait = Wait { handle, writing, op, next: null_mut() };
    let wait = &raw mut wait;
    let mut end = addr_of_mut!(WAITS);
    while !(*end).is_null() {
        end = &raw mut (**end).next;
    }
    *end = wait;
    let mut timer = Timer::NONE;
    let timer = &raw mut timer;
    if ms >= 0 {
        add_timer(timer, ms.saturating_mul(1_000_000), op, 0);
    }
    schedule();
    let mut place = addr_of_mut!(WAITS);
    while !(*place).is_null() {
        if *place == wait {
            *place = (*wait).next;
            break;
        }
        place = &raw mut (**place).next;
    }
    remove_timer(timer);
    (*op).chosen
}

/// Those who wait for the handle: it is going to be closed.
pub unsafe fn wake_system(handle: i64) {
    let mut w = WAITS;
    while !w.is_null() {
        if (*w).handle == handle && !(*(*w).op).fired {
            wake((*w).op, -1);
        }
        w = (*w).next;
    }
}

/// The other tasks have a turn.
pub unsafe fn give_turn() {
    make_ready(CURRENT);
    schedule();
}

pub unsafe fn sleep(ms: i64) {
    let mut op = Op::new();
    let mut timer = Timer::NONE;
    let timer = &raw mut timer;
    add_timer(timer, ms.saturating_mul(1_000_000), &raw mut op, 0);
    schedule();
    remove_timer(timer);
}

// ---- the turns ----

unsafe fn destroy(t: *mut Task) {
    if (*t).prior.is_null() {
        ALL = (*t).later;
    } else {
        (*(*t).prior).later = (*t).later;
    }
    if !(*t).later.is_null() {
        (*(*t).later).prior = (*t).prior;
    }
    (*t).stack.free();
    raw_free(t);
}

unsafe fn reap() {
    if !FINISHED.is_null() && FINISHED != CURRENT {
        destroy(FINISHED);
        FINISHED = null_mut();
    }
}

/// The main program has ended: the other tasks do not run again. How many there were.
pub unsafe fn discard() -> i64 {
    reap();
    let mut count = 0;
    while !ALL.is_null() {
        destroy(ALL);
        count += 1;
    }
    READY_FIRST = null_mut();
    READY_LAST = null_mut();
    TIMERS = null_mut();
    WAITS = null_mut();
    count
}

/// Goes to another task; the current one is already registered somewhere, or has ended.
pub unsafe fn schedule() {
    static mut TURNS: u32 = 0;
    // tasks that are always ready do not stop the others from seeing the system
    if !WAITS.is_null() && !READY_FIRST.is_null() {
        TURNS = TURNS.wrapping_add(1);
        if TURNS % 16 == 0 {
            poll_system(Some(Duration::ZERO));
        }
    }
    loop {
        if !TIMERS.is_null() {
            expire_timers();
        }
        if !READY_FIRST.is_null() {
            break;
        }
        let time = next_deadline().map(|d| Duration::from_nanos((d - now()).max(0) as u64));
        if WAITS.is_null() {
            let Some(time) = time else { die("deadlock: all tasks are blocked waiting on channels") };
            be_flush();
            std::thread::sleep(time);
        } else {
            be_flush();
            poll_system(time);
        }
    }
    let (to, from) = (READY_FIRST, CURRENT);
    READY_FIRST = (*to).next;
    if READY_FIRST.is_null() {
        READY_LAST = null_mut();
    }
    if to != from {
        CURRENT = to;
        system::switch(&raw mut (*from).stack, &raw const (*to).stack);
        reap();
    }
}

/// Where each task starts, in its own stack.
pub unsafe extern "C" fn body() -> ! {
    reap();
    if let Some(entry) = (*CURRENT).entry {
        entry((*CURRENT).argument);
    }
    FINISHED = CURRENT;
    schedule();
    unreachable!("a task that ended does not run again")
}

#[no_mangle]
pub unsafe extern "C" fn be_spawn(entry: extern "C" fn(i64), argument: i64) {
    if !STARTED {
        be_flush(); // what was printed before the first task
        STARTED = true;
        system::watch_stacks(addr_of_mut!(MAIN));
    }
    let Some(stack) = Stack::new() else { die("out of memory: too many tasks") };
    let t: *mut Task = raw(size_of::<Task>()).cast();
    t.write(Task { stack, entry: Some(entry), argument, next: null_mut(), prior: null_mut(), later: ALL });
    if !ALL.is_null() {
        (*ALL).prior = t;
    }
    ALL = t;
    // as in Fogu, the new task runs right away, until it waits; the one that started it comes next
    let from = CURRENT;
    (*from).next = READY_FIRST;
    READY_FIRST = from;
    if READY_LAST.is_null() {
        READY_LAST = from;
    }
    CURRENT = t;
    system::switch(&raw mut (*from).stack, &raw const (*t).stack);
    reap();
}
