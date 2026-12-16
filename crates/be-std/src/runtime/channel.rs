//! Channels and `select`. The values travel as 8 bytes; 0 is the `nil` of a closed channel.

use super::memory::{drop_value, raw, raw_free, raw_zeroed, value};
use super::output::die;
use super::task::{add_timer, remove_timer, schedule, wake, Op, Timer};
use super::text::Str;
use std::ptr::null_mut;

/// In the queue of a channel, from the stack of the task or the `select` that waits.
struct Waiter {
    op: *mut Op,
    index: i64,
    value: i64,
    next: *mut Waiter,
}

impl Waiter {
    const NONE: Waiter = Waiter { op: null_mut(), index: 0, value: 0, next: null_mut() };
}

struct Channel {
    items: *mut i64,
    capacity: i64,
    first: i64,
    count: i64,
    references: i64,
    closed: bool,
    receivers: *mut Waiter,
    senders: *mut Waiter,
}

impl Channel {
    unsafe fn push(&mut self, v: i64) {
        *self.items.add(((self.first + self.count) % self.capacity) as usize) = v;
        self.count += 1;
    }

    unsafe fn pop(&mut self) -> i64 {
        let v = *self.items.add(self.first as usize);
        self.first = (self.first + 1) % self.capacity;
        self.count -= 1;
        v
    }
}

unsafe fn channel<'a>(h: i64) -> &'a mut Channel {
    &mut *(h as *mut Channel)
}

fn closed() -> ! {
    die("send on a closed channel")
}

/// The first one that still waits.
unsafe fn take(queue: *mut *mut Waiter) -> Option<*mut Waiter> {
    while !(*queue).is_null() {
        let w = *queue;
        *queue = (*w).next;
        if !(*(*w).op).fired {
            return Some(w);
        }
    }
    None
}

unsafe fn add(mut queue: *mut *mut Waiter, w: *mut Waiter) {
    (*w).next = null_mut();
    while !(*queue).is_null() {
        queue = &raw mut (**queue).next;
    }
    *queue = w;
}

unsafe fn remove(mut queue: *mut *mut Waiter, w: *mut Waiter) {
    while !(*queue).is_null() {
        if *queue == w {
            *queue = (*w).next;
            return;
        }
        queue = &raw mut (**queue).next;
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_new(capacity: i64) -> i64 {
    if !(0..=1 << 24).contains(&capacity) {
        die("invalid channel capacity");
    }
    let c: *mut Channel = value(size_of::<Channel>()).cast();
    let items = if capacity > 0 { raw(capacity as usize * 8).cast() } else { null_mut() };
    c.write(Channel { items, capacity, first: 0, count: 0, references: 1, closed: false, receivers: null_mut(), senders: null_mut() });
    c as i64
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_retain(c: i64) -> i64 {
    if c != 0 {
        channel(c).references += 1;
    }
    c
}

/// 1 if it was the last reference: the caller frees what was left in the channel.
#[no_mangle]
pub unsafe extern "C" fn be_chan_release(c: i64) -> i64 {
    if c == 0 {
        return 0;
    }
    channel(c).references -= 1;
    i64::from(channel(c).references == 0)
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_drain(h: i64) -> i64 {
    let c = channel(h);
    if c.count > 0 { c.pop() } else { 0 }
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_free(h: i64) {
    raw_free(channel(h).items);
    drop_value(h as *mut Channel);
}

unsafe fn try_send(h: i64, v: i64) -> bool {
    let c = channel(h);
    if c.closed {
        closed();
    }
    if let Some(w) = take(&raw mut c.receivers) {
        (*(*w).op).received = v;
        wake((*w).op, (*w).index);
        return true;
    }
    if c.count < c.capacity {
        c.push(v);
        return true;
    }
    false
}

unsafe fn try_receive(h: i64) -> Option<i64> {
    let c = channel(h);
    if c.count > 0 {
        let v = c.pop();
        if let Some(w) = take(&raw mut c.senders) {
            c.push((*w).value);
            wake((*w).op, (*w).index);
        }
        return Some(v);
    }
    if let Some(w) = take(&raw mut c.senders) {
        let v = (*w).value;
        wake((*w).op, (*w).index);
        return Some(v);
    }
    c.closed.then_some(0)
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_send(h: i64, v: i64) {
    if try_send(h, v) {
        return;
    }
    let mut op = Op::new();
    let op = &raw mut op;
    let mut w = Waiter { op, value: v, ..Waiter::NONE };
    add(&raw mut channel(h).senders, &raw mut w);
    schedule();
    if (*op).closed {
        closed();
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_receive(h: i64) -> i64 {
    if let Some(v) = try_receive(h) {
        return v;
    }
    let mut op = Op::new();
    let op = &raw mut op;
    let mut w = Waiter { op, ..Waiter::NONE };
    add(&raw mut channel(h).receivers, &raw mut w);
    schedule();
    (*op).received
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_close(h: i64) {
    let c = channel(h);
    if c.closed {
        return;
    }
    c.closed = true;
    while let Some(w) = take(&raw mut c.receivers) {
        wake((*w).op, (*w).index);
    }
    while let Some(w) = take(&raw mut c.senders) {
        (*(*w).op).closed = true;
        wake((*w).op, (*w).index);
    }
}

#[no_mangle]
pub unsafe extern "C" fn be_chan_len(h: i64) -> i64 {
    channel(h).count
}

// ---- select: the cases are added in order, and then it waits ----

enum Kind {
    Receive,
    Send,
    /// Nanoseconds.
    Timeout,
}

struct Case {
    kind: Kind,
    channel: i64,
    value: i64,
    waiter: Waiter,
    timer: Timer,
}

struct Select {
    count: i64,
    received: i64,
}

unsafe fn case(h: i64, i: i64) -> *mut Case {
    (h as *mut Select).add(1).cast::<Case>().add(i as usize)
}

#[no_mangle]
pub unsafe extern "C" fn be_select_new(count: i64) -> i64 {
    let size = size_of::<Select>() + count as usize * size_of::<Case>();
    let s: *mut Select = raw_zeroed(size).cast();
    (*s).count = count;
    s as i64
}

unsafe fn set_case(s: i64, i: i64, kind: Kind, channel: i64, value: i64) {
    case(s, i).write(Case { kind, channel, value, waiter: Waiter::NONE, timer: Timer::NONE });
}
#[no_mangle]
pub unsafe extern "C" fn be_select_receive(s: i64, i: i64, c: i64) {
    set_case(s, i, Kind::Receive, c, 0);
}
#[no_mangle]
pub unsafe extern "C" fn be_select_send(s: i64, i: i64, c: i64, v: i64) {
    set_case(s, i, Kind::Send, c, v);
}
#[no_mangle]
pub unsafe extern "C" fn be_select_timeout(s: i64, i: i64, ns: i64) {
    set_case(s, i, Kind::Timeout, 0, ns);
}

/// The index of the case that went ahead, or -1 for `default`.
#[no_mangle]
pub unsafe extern "C" fn be_select_wait(h: i64, has_default: i64) -> i64 {
    let s = h as *mut Select;
    let count = (*s).count;
    // sending to a closed channel is an error even if another case is ready
    for i in 0..count {
        let c = case(h, i);
        if matches!((*c).kind, Kind::Send) && channel((*c).channel).closed {
            closed();
        }
    }
    // the first case to try rotates: a closed channel, always ready, does not starve the others
    static mut TURN: u64 = 0;
    let first = TURN;
    TURN = TURN.wrapping_add(1);
    for k in 0..count as u64 {
        let i = (first.wrapping_add(k) % count as u64) as i64;
        let c = case(h, i);
        let done = match (*c).kind {
            Kind::Receive => match try_receive((*c).channel) {
                Some(v) => {
                    (*s).received = v;
                    true
                }
                None => false,
            },
            Kind::Send => try_send((*c).channel, (*c).value),
            Kind::Timeout => (*c).value <= 0,
        };
        if done {
            return i;
        }
    }
    if has_default != 0 {
        return -1;
    }
    let mut op = Op::new();
    let op = &raw mut op;
    for i in 0..count {
        let c = case(h, i);
        (*c).waiter = Waiter { op, index: i, value: (*c).value, next: null_mut() };
        match (*c).kind {
            Kind::Receive => add(&raw mut channel((*c).channel).receivers, &raw mut (*c).waiter),
            Kind::Send => add(&raw mut channel((*c).channel).senders, &raw mut (*c).waiter),
            Kind::Timeout => add_timer(&raw mut (*c).timer, (*c).value, op, i),
        }
    }
    schedule();
    for i in 0..count {
        let c = case(h, i);
        match (*c).kind {
            Kind::Receive => remove(&raw mut channel((*c).channel).receivers, &raw mut (*c).waiter),
            Kind::Send => remove(&raw mut channel((*c).channel).senders, &raw mut (*c).waiter),
            Kind::Timeout => remove_timer(&raw mut (*c).timer),
        }
    }
    if (*op).closed {
        closed();
    }
    (*s).received = (*op).received;
    (*op).chosen
}

#[no_mangle]
pub unsafe extern "C" fn be_select_received(s: i64) -> i64 {
    (*(s as *const Select)).received
}
#[no_mangle]
pub unsafe extern "C" fn be_select_free(s: i64) {
    raw_free(s as *mut Select);
}

// text channels: the same value, seen as a pointer
#[no_mangle]
pub unsafe extern "C" fn be_chan_send_s(c: i64, v: Str) {
    be_chan_send(c, v as i64);
}
#[no_mangle]
pub unsafe extern "C" fn be_chan_receive_s(c: i64) -> Str {
    be_chan_receive(c) as Str
}
#[no_mangle]
pub unsafe extern "C" fn be_chan_drain_s(c: i64) -> Str {
    be_chan_drain(c) as Str
}
#[no_mangle]
pub unsafe extern "C" fn be_select_send_s(s: i64, i: i64, c: i64, v: Str) {
    be_select_send(s, i, c, v as i64);
}
#[no_mangle]
pub unsafe extern "C" fn be_select_received_s(s: i64) -> Str {
    be_select_received(s) as Str
}
