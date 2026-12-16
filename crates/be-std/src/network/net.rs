//! `be:net`: TCP and UDP sockets that never block the thread. What has to wait gives the turn to the
//! other tasks (`task::wait_system`).

use crate::buffer::Buffer;
use crate::global::Global;
use crate::runtime::task::{self, Poll};
use crate::runtime::text::{bytes, Str};
use crate::system::reason;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read};
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;

// what the module copies right after the call, before any other task runs
static TEXT: Global<Buffer> = Global::new(Buffer::new());
static SENDER: Global<Buffer> = Global::new(Buffer::new());
static PROBLEM: Global<Buffer> = Global::new(Buffer::new());

#[no_mangle]
pub unsafe extern "C" fn be_net_text() -> Str {
    TEXT.get().pointer()
}
#[no_mangle]
pub unsafe extern "C" fn be_net_sender() -> Str {
    SENDER.get().pointer()
}
#[no_mangle]
pub unsafe extern "C" fn be_net_problem() -> Str {
    PROBLEM.get().pointer()
}

type Done<T = ()> = Result<T, String>;

const CLOSED: &str = "the connection is closed";

fn problem(what: &str, e: &io::Error) -> String {
    format!("{what}: {}", reason(e))
}

/// The result, or 0 and the problem.
fn tell(done: Done<i64>) -> i64 {
    done.unwrap_or_else(|text| {
        unsafe { PROBLEM.get() }.set(text);
        0
    })
}

fn set_text(text: impl AsRef<[u8]>) {
    unsafe { TEXT.get() }.set(text);
}

/// Addresses are only for messages when they are not valid: there any text will do.
unsafe fn text(s: Str) -> String {
    String::from_utf8_lossy(bytes(s)).into_owned()
}

// ---- asking the system which sockets are ready ----

#[cfg(unix)]
mod system {
    pub use libc::{poll, pollfd, POLLIN, POLLOUT};
    pub type Count = libc::nfds_t;
    pub type Handle = std::os::fd::RawFd;
    pub fn handle(s: &socket2::Socket) -> i64 {
        std::os::fd::AsRawFd::as_raw_fd(s).into()
    }
}
#[cfg(windows)]
#[allow(non_camel_case_types)]
mod system {
    #[repr(C)]
    pub struct pollfd {
        pub fd: Handle,
        pub events: i16,
        pub revents: i16,
    }
    pub const POLLIN: i16 = 0x0300;
    pub const POLLOUT: i16 = 0x0010;
    pub type Count = u32;
    pub type Handle = usize;
    extern "system" {
        #[link_name = "WSAPoll"]
        pub fn poll(items: *mut pollfd, count: Count, ms: i32) -> i32;
    }
    pub fn handle(s: &socket2::Socket) -> i64 {
        std::os::windows::io::AsRawSocket::as_raw_socket(s) as i64
    }
}
use system::{handle, pollfd};

fn poll(items: &mut [Poll], time: Option<Duration>) {
    static ASKED: Global<Vec<pollfd>> = Global::new(Vec::new());
    let asked = unsafe { ASKED.get() };
    asked.clear();
    asked.extend(items.iter().map(|i| pollfd {
        fd: i.handle as system::Handle,
        events: if i.writing { system::POLLOUT } else { system::POLLIN },
        revents: 0,
    }));
    let ms = time.map_or(-1, |t| t.as_nanos().div_ceil(1_000_000).min(1_000_000_000) as i32);
    let n = unsafe { system::poll(asked.as_mut_ptr(), asked.len() as system::Count, ms) };
    if n < 0 && io::Error::last_os_error().kind() == ErrorKind::Interrupted {
        return;
    }
    // errors count as ready: the operation says what they are
    for (item, asked) in items.iter_mut().zip(asked) {
        item.ready = n < 0 || asked.revents != 0;
    }
}

/// Tasks can wait for the handles of the system.
pub fn use_poller() {
    task::set_poller(poll);
}

// ---- the sockets of the program: an id never means another socket, even after it is closed ----

struct Open {
    socket: Socket,
    /// In milliseconds; -1 is without limit.
    timeout: i64,
    /// The other side will not write more.
    ended: bool,
    buffer: Vec<u8>,
}
#[derive(Default)]
struct Entry {
    generation: i64,
    open: Option<Open>,
}
static ENTRIES: Global<Vec<Entry>> = Global::new(Vec::new());

/// The reference is only good until the next wait: the others can open and close.
fn find<'a>(id: i64) -> Option<&'a mut Open> {
    let entry = unsafe { ENTRIES.get() }.get_mut(((id & 0xFFFF_FFFF) - 1) as usize)?;
    if entry.generation == id >> 32 { entry.open.as_mut() } else { None }
}
fn open<'a>(id: i64) -> Done<&'a mut Open> {
    find(id).ok_or_else(|| CLOSED.to_string())
}

fn keep(socket: Socket) -> i64 {
    let entries = unsafe { ENTRIES.get() };
    let i = entries.iter().position(|e| e.open.is_none()).unwrap_or_else(|| {
        entries.push(Entry::default());
        entries.len() - 1
    });
    let entry = &mut entries[i];
    entry.generation += 1;
    entry.open = Some(Open { socket, timeout: -1, ended: false, buffer: Vec::new() });
    entry.generation << 32 | (i as i64 + 1)
}

#[no_mangle]
pub unsafe extern "C" fn be_net_close(id: i64) {
    let Some(o) = find(id) else { return };
    task::wake_system(handle(&o.socket));
    ENTRIES.get()[((id & 0xFFFF_FFFF) - 1) as usize].open = None;
}
#[no_mangle]
pub extern "C" fn be_net_is_open(id: i64) -> i64 {
    find(id).is_some().into()
}
#[no_mangle]
pub extern "C" fn be_net_set_timeout(id: i64, ms: i64) {
    if let Some(o) = find(id) {
        o.timeout = if ms > 0 { ms } else { -1 };
    }
}

/// Until the socket is ready; it can also be closed meanwhile.
fn wait_for(id: i64, writing: bool) -> Done {
    let o = open(id)?;
    let ready = unsafe { task::wait_system(handle(&o.socket), writing, o.timeout) };
    if ready < 0 {
        return Err(CLOSED.into());
    }
    open(id)?;
    if ready == 0 { Err("timed out".into()) } else { Ok(()) }
}

/// Does `f` with the socket, as many times as it takes until it does not have to wait.
fn until_done<T>(id: i64, writing: bool, what: &str, mut f: impl FnMut(&mut Open) -> io::Result<T>) -> Done<T> {
    loop {
        match f(open(id)?) {
            Ok(v) => return Ok(v),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => wait_for(id, writing)?,
            Err(e) => return Err(problem(what, &e)),
        }
    }
}

/// What never has to wait also gives the turn, now and then.
pub(super) fn count_operation() {
    static COUNT: Global<u32> = Global::new(0);
    let count = unsafe { COUNT.get() };
    *count = count.wrapping_add(1);
    if *count % 32 == 0 {
        unsafe { task::give_turn() };
    }
}

// ---- addresses ----

/// Asking for the addresses of a name stops the thread, so it is another one that does it.
fn look_up(host: &str, port: u16, what: &str) -> Done<Vec<SocketAddr>> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let (send, receive) = mpsc::channel();
    let name = host.to_string();
    let ask = move || {
        let found = (name.as_str(), port).to_socket_addrs().map(|all| all.collect::<Vec<_>>());
        let _ = send.send(found);
    };
    let thread = std::thread::Builder::new().spawn(ask);
    let mut ms = 1;
    let found = loop {
        if let Err(e) = &thread {
            return Err(problem(what, e));
        }
        match receive.try_recv() {
            Ok(found) => break found,
            Err(mpsc::TryRecvError::Disconnected) => break Err(ErrorKind::Other.into()),
            Err(mpsc::TryRecvError::Empty) => unsafe { task::sleep(ms) },
        }
        ms = (ms + 1).min(10);
    };
    found.map_err(|e| {
        let why = reason(&e);
        format!("{what}: {}", why.strip_prefix("failed to lookup address information: ").unwrap_or(&why))
    })
}

/// "host:port" or "[::1]:port"; without a host, every address of the machine.
fn parse(address: &str, passive: bool) -> Done<Vec<SocketAddr>> {
    let invalid = || format!("{}: is not an address: use host:port", if address.is_empty() { "\"\"" } else { address });
    let (host, port) = address.rsplit_once(':').ok_or_else(invalid)?;
    let port: u16 = Some(port).filter(|p| p.bytes().all(|c| c.is_ascii_digit())).and_then(|p| p.parse().ok()).ok_or_else(invalid)?;
    let inside = host.strip_prefix('[').and_then(|h| h.strip_suffix(']'));
    let host = match inside {
        Some(h) => h,
        None if host.contains(':') => return Err(invalid()),
        None => host,
    };
    if host.is_empty() {
        return if passive { Ok(vec![(Ipv4Addr::UNSPECIFIED, port).into()]) } else { Err(invalid()) };
    }
    look_up(host, port, address)
}

/// Does `f` with each address until one is good.
fn first_good(address: &str, all: &[SocketAddr], f: impl Fn(&SocketAddr) -> Result<Socket, String>) -> Done<i64> {
    use_poller();
    let mut last = format!("{address}: it has no addresses");
    for a in all {
        match f(a) {
            Ok(socket) => return Ok(keep(socket)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn new_socket(a: &SocketAddr, kind: Type) -> io::Result<Socket> {
    Socket::new(Domain::for_address(*a), kind, Some(if kind == Type::STREAM { Protocol::TCP } else { Protocol::UDP }))
}

fn bind(address: &str, kind: Type) -> Done<i64> {
    let bound = |a: &SocketAddr| {
        let s = new_socket(a, kind)?;
        #[cfg(windows)]
        exclusive(&s);
        #[cfg(unix)]
        if kind == Type::STREAM {
            let _ = s.set_reuse_address(true);
        }
        s.bind(&(*a).into())?;
        if kind == Type::STREAM {
            s.listen(1024)?;
        }
        s.set_nonblocking(true)?;
        Ok(s)
    };
    first_good(address, &parse(address, true)?, |a| bound(a).map_err(|e| problem(address, &e)))
}
/// No other program can take the same address.
#[cfg(windows)]
fn exclusive(s: &Socket) {
    const SOL_SOCKET: i32 = 0xFFFF;
    const SO_EXCLUSIVEADDRUSE: i32 = !4;
    extern "system" {
        fn setsockopt(s: usize, level: i32, name: i32, value: *const i32, length: i32) -> i32;
    }
    unsafe { setsockopt(handle(s) as usize, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &1, 4) };
}
#[no_mangle]
pub unsafe extern "C" fn be_net_listen(address: Str) -> i64 {
    tell(bind(&text(address), Type::STREAM))
}
#[no_mangle]
pub unsafe extern "C" fn be_net_bind(address: Str) -> i64 {
    tell(bind(&text(address), Type::DGRAM))
}

#[no_mangle]
pub extern "C" fn be_net_accept(id: i64) -> i64 {
    count_operation();
    let accepted = until_done(id, false, "accept", |o| loop {
        match o.socket.accept() {
            // the other side gave up before
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset) => {}
            other => break other,
        }
    });
    tell(accepted.and_then(|(s, _)| {
        s.set_nonblocking(true).map_err(|e| problem("accept", &e))?;
        let _ = s.set_tcp_nodelay(true);
        Ok(keep(s))
    }))
}

fn connect(address: &str, ms: i64) -> Done<i64> {
    let connected = |a: &SocketAddr| {
        let fail = |e: io::Error| problem(address, &e);
        let s = new_socket(a, Type::STREAM).map_err(fail)?;
        s.set_nonblocking(true).map_err(fail)?;
        let _ = s.set_tcp_nodelay(true);
        if let Err(e) = s.connect(&(*a).into()) {
            #[cfg(unix)]
            let waits = e.raw_os_error() == Some(libc::EINPROGRESS);
            #[cfg(not(unix))]
            let waits = e.kind() == ErrorKind::WouldBlock;
            if !waits {
                return Err(fail(e));
            }
            if unsafe { task::wait_system(handle(&s), true, if ms > 0 { ms } else { -1 }) } == 0 {
                return Err(format!("{address}: timed out"));
            }
            if let Some(e) = s.take_error().unwrap_or_else(Some) {
                return Err(fail(e));
            }
        }
        Ok(s)
    };
    first_good(address, &parse(address, false)?, connected)
}
#[no_mangle]
pub unsafe extern "C" fn be_net_connect(address: Str, ms: i64) -> i64 {
    tell(connect(&text(address), ms))
}

/// 0 the own address, 1 the one of the other side
#[no_mangle]
pub extern "C" fn be_net_address(id: i64, peer: i64) {
    let address = find(id).and_then(|o| if peer != 0 { o.socket.peer_addr() } else { o.socket.local_addr() }.ok()?.as_socket());
    set_text(address.map_or(String::new(), |a| a.to_string()));
}

// ---- writing and reading ----

/// A closed connection is an error for the program, not a signal that ends it.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NO_SIGNAL: i32 = libc::MSG_NOSIGNAL;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const NO_SIGNAL: i32 = 0; // socket2 says it to each socket

pub(super) fn write(id: i64, mut data: &[u8]) -> Done<i64> {
    while !data.is_empty() {
        let part = &data[..data.len().min(1 << 20)];
        let n = until_done(id, true, "write", |o| o.socket.send_with_flags(part, NO_SIGNAL))?;
        data = &data[n..];
    }
    open(id).map(|_| 1)
}
#[no_mangle]
pub unsafe extern "C" fn be_net_write(id: i64, data: Str) -> i64 {
    count_operation();
    tell(write(id, bytes(data)))
}

/// Nothing more will be written: the other side sees the end.
#[no_mangle]
pub extern "C" fn be_net_finish(id: i64) {
    if let Some(o) = find(id) {
        let _ = o.socket.shutdown(Shutdown::Write);
    }
}

/// More bytes to the buffer, or the end.
fn receive_more(id: i64) -> Done {
    static BYTES: Global<Vec<u8>> = Global::new(Vec::new());
    until_done(id, false, "read", |o| {
        let room = unsafe { BYTES.get() };
        room.resize(65536, 0);
        let n = (&o.socket).read(room)?;
        o.buffer.extend(&room[..n]);
        o.ended = n == 0;
        Ok(())
    })
}

/// For `be:http`: what was received and nobody took.
pub(super) fn held<'a>(id: i64) -> Done<&'a mut Vec<u8>> {
    open(id).map(|o| &mut o.buffer)
}

/// Can it be used for another message? Not if the other side has closed it, or wrote what nobody asked for.
pub(super) fn is_quiet(id: i64) -> bool {
    let Some(o) = find(id) else { return false };
    !o.ended && o.buffer.is_empty() && matches!(o.socket.peek(&mut [MaybeUninit::uninit()]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
}

/// More to `held`, with a limit that is only of this time; false at the end.
pub(super) fn receive_within(id: i64, limit: Option<Duration>) -> Done<bool> {
    let o = open(id)?;
    if o.ended {
        return Ok(false);
    }
    let before = o.timeout;
    if let Some(limit) = limit {
        o.timeout = limit.as_millis().clamp(1, 1 << 40) as i64;
    }
    let done = receive_more(id);
    if let Some(o) = find(id) {
        o.timeout = before;
    }
    done?;
    Ok(!open(id)?.ended)
}

/// The first `n` bytes of the buffer are the text, and `skip` more are left out.
fn take(o: &mut Open, n: usize, skip: usize) -> Done<i64> {
    if o.buffer[..n].contains(&0) {
        return Err("read: it is not text: it has a zero byte".into());
    }
    set_text(&o.buffer[..n]);
    o.buffer.drain(..n + skip);
    Ok(1)
}

/// How many bytes do not end in the middle of a character.
fn whole_characters(b: &[u8]) -> usize {
    let back = b.iter().rev().take(3).take_while(|c| **c & 0xC0 == 0x80).count();
    let Some(first) = b.len().checked_sub(back + 1) else { return b.len() };
    let needs = match b[first] {
        0xF0.. => 4,
        0xE0.. => 3,
        0xC0.. => 2,
        _ => 1,
    };
    if needs > back + 1 { first } else { b.len() }
}

/// 1 text, 2 the end
fn read(id: i64) -> Done<i64> {
    loop {
        let o = open(id)?;
        let n = if o.ended { o.buffer.len() } else { whole_characters(&o.buffer) };
        if n > 0 {
            return take(o, n, 0);
        }
        if o.ended {
            return Ok(2);
        }
        receive_more(id)?;
    }
}
#[no_mangle]
pub extern "C" fn be_net_read(id: i64) -> i64 {
    count_operation();
    tell(read(id))
}

fn read_line(id: i64) -> Done<i64> {
    const LONGEST: usize = 16 * 1024 * 1024;
    let mut seen = 0;
    loop {
        let o = open(id)?;
        // another task can have read from it meanwhile
        let from = if seen > o.buffer.len() { 0 } else { seen };
        if let Some(end) = o.buffer[from..].iter().position(|c| *c == b'\n').map(|n| from + n) {
            let cr = usize::from(end > 0 && o.buffer[end - 1] == b'\r');
            return take(o, end - cr, 1 + cr);
        }
        if o.ended {
            let n = o.buffer.len();
            return if n > 0 { take(o, n, 0) } else { Ok(2) };
        }
        if o.buffer.len() > LONGEST {
            return Err("read: the line is too long".into());
        }
        seen = o.buffer.len();
        receive_more(id)?;
    }
}
#[no_mangle]
pub extern "C" fn be_net_read_line(id: i64) -> i64 {
    count_operation();
    tell(read_line(id))
}

fn read_bytes(id: i64, n: i64) -> Done<i64> {
    let n = usize::try_from(n).map_err(|_| "read: a negative number of bytes")?;
    loop {
        let o = open(id)?;
        if o.buffer.len() >= n {
            return take(o, n, 0);
        }
        if o.ended {
            return Err("read: the connection ended before".into());
        }
        receive_more(id)?;
    }
}
#[no_mangle]
pub extern "C" fn be_net_read_bytes(id: i64, n: i64) -> i64 {
    count_operation();
    tell(read_bytes(id, n))
}

fn read_all(id: i64) -> Done<i64> {
    loop {
        let o = open(id)?;
        if o.ended {
            let n = o.buffer.len();
            return take(o, n, 0);
        }
        receive_more(id)?;
    }
}
#[no_mangle]
pub extern "C" fn be_net_read_all(id: i64) -> i64 {
    tell(read_all(id))
}

// ---- UDP ----

fn send(id: i64, address: &str, data: &[u8]) -> Done<i64> {
    let to = *parse(address, false)?.first().ok_or_else(|| format!("{address}: it has no addresses"))?;
    until_done(id, true, address, |o| o.socket.send_to_with_flags(data, &to.into(), NO_SIGNAL)).map(|_| 1)
}
#[no_mangle]
pub unsafe extern "C" fn be_net_send(id: i64, address: Str, data: Str) -> i64 {
    count_operation();
    tell(send(id, &text(address), bytes(data)))
}

/// A socket that only talks with one address.
#[no_mangle]
pub unsafe extern "C" fn be_net_udp_connect(address: Str) -> i64 {
    let address = text(address);
    let connected = |a: &SocketAddr| {
        let s = new_socket(a, Type::DGRAM)?;
        s.connect(&(*a).into())?;
        s.set_nonblocking(true)?;
        Ok(s)
    };
    tell(parse(&address, false).and_then(|all| first_good(&address, &all, |a| connected(a).map_err(|e| problem(&address, &e)))))
}

#[no_mangle]
pub extern "C" fn be_net_receive(id: i64) -> i64 {
    count_operation();
    tell(until_done(id, false, "receive", receive_from).and_then(|(text, from)| {
        if text.contains(&0) {
            return Err("receive: it is not text: it has a zero byte".into());
        }
        set_text(text);
        unsafe { SENDER.get() }.set(from);
        Ok(1)
    }))
}
fn receive_from(o: &mut Open) -> io::Result<(Vec<u8>, String)> {
    loop {
        let mut data = Vec::with_capacity(65536);
        match o.socket.recv_from(data.spare_capacity_mut()) {
            // on Windows: an earlier `send` found nobody
            Err(e) if cfg!(windows) && e.kind() == ErrorKind::ConnectionReset => {}
            Err(e) => return Err(e),
            Ok((n, from)) => {
                unsafe { data.set_len(n) };
                return Ok((data, from.as_socket().map_or(String::new(), |a| a.to_string())));
            }
        }
    }
}

// ---- the addresses of a name ----

static FOUND: Global<VecDeque<SocketAddr>> = Global::new(VecDeque::new());

#[no_mangle]
pub unsafe extern "C" fn be_net_resolve(host: Str) -> i64 {
    let host = text(host);
    let found = if host.is_empty() { Err("resolve: there is no name".into()) } else { look_up(&host, 0, &host) };
    tell(found.map(|all| {
        *FOUND.get() = all.into();
        1
    }))
}
/// The next address: 0 when there are no more.
#[no_mangle]
pub unsafe extern "C" fn be_net_next_line() -> i64 {
    let next = FOUND.get().pop_front();
    if let Some(a) = next {
        set_text(a.ip().to_string());
    }
    next.is_some().into()
}
