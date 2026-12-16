/* The C side of be:net (std/net.bex): TCP and UDP sockets that never block the thread. What has to
 * wait gives the turn to the other tasks (be_wait_system, in runtime/be_rt.c). */
#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE 1
#define _DARWIN_C_SOURCE 1
#define _CRT_SECURE_NO_WARNINGS 1
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(_WIN32)
#if !defined(_WIN32_WINNT) || _WIN32_WINNT < 0x0600
#undef _WIN32_WINNT
#define _WIN32_WINNT 0x0600
#endif
#define WIN32_LEAN_AND_MEAN 1
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#if defined(_MSC_VER)
#pragma comment(lib, "ws2_32")
#endif
typedef SOCKET Socket;
typedef int Length;
#define NO_SOCKET INVALID_SOCKET
#define close_socket closesocket
#define last_error() WSAGetLastError()
#define WOULD_BLOCK(e) ((e) == WSAEWOULDBLOCK)
#define IN_PROGRESS(e) ((e) == WSAEWOULDBLOCK || (e) == WSAEINPROGRESS)
#define INTERRUPTED(e) ((e) == WSAEINTR)
#else
#include <fcntl.h>
#include <netdb.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <pthread.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int Socket;
typedef socklen_t Length;
#define NO_SOCKET (-1)
#define close_socket close
#define last_error() errno
#define WOULD_BLOCK(e) ((e) == EAGAIN || (e) == EWOULDBLOCK)
#define IN_PROGRESS(e) ((e) == EINPROGRESS)
#define INTERRUPTED(e) ((e) == EINTR)
#endif
#if !defined(MSG_NOSIGNAL)
#define MSG_NOSIGNAL 0
#endif

/* runtime/be_rt.c */
typedef struct { int64_t handle; int writing, ready; } BePoll;
void be_die_error(const char *message);
void be_set_poller(void (*)(BePoll *, int64_t, int64_t));
int64_t be_wait_system(int64_t handle, int64_t writing, int64_t ms);
void be_wake_system(int64_t handle);
void be_yield(void);
void be_sleep_ms(int64_t ms);

typedef struct { char *at; size_t length, capacity; } Text;
static void reserve(Text *t, size_t n) {
    if (t->length + n + 1 <= t->capacity) return;
    t->capacity = (t->length + n + 1) * 2;
    t->at = realloc(t->at, t->capacity);
    if (!t->at) be_die_error("out of memory");
}
static void add(Text *t, const char *s, size_t n) {
    reserve(t, n);
    memcpy(t->at + t->length, s, n);
    t->at[t->length += n] = 0;
}
static void set(Text *t, const char *s) {
    t->length = 0;
    add(t, s, strlen(s));
}

/* what the module copies right after the call, before any other task runs */
static Text text, sender, problem;
const char *be_net_text(void) { return text.at; }
const char *be_net_sender(void) { return sender.at; }
const char *be_net_problem(void) { return problem.at; }

static int64_t fail(const char *what, const char *why) {
    set(&problem, what);
    add(&problem, ": ", 2);
    add(&problem, why, strlen(why));
    return 0;
}
static int64_t fail_code(const char *what, int code) {
#if defined(_WIN32)
    char why[512];
    wchar_t w[256];
    DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, (DWORD)code, 0, w, 256, NULL);
    while (n && (w[n - 1] == L'\n' || w[n - 1] == L'\r' || w[n - 1] == L'.')) n--;
    w[n < 256 ? n : 255] = 0;
    if (!WideCharToMultiByte(CP_UTF8, 0, w, -1, why, sizeof why, NULL, NULL)) strcpy(why, "unknown error");
    return fail(what, why);
#else
    return fail(what, strerror(code));
#endif
}

static void poll_sockets(BePoll *items, int64_t count, int64_t timeout_ns) {
    static struct pollfd *p;
    static int64_t capacity;
    if (count > capacity) {
        capacity = count * 2;
        p = realloc(p, (size_t)capacity * sizeof *p);
        if (!p) be_die_error("out of memory");
    }
    for (int64_t i = 0; i < count; i++) {
        p[i].fd = (Socket)items[i].handle;
        p[i].events = items[i].writing ? POLLOUT : POLLIN;
        p[i].revents = 0;
    }
    int64_t ms = timeout_ns < 0 ? -1 : timeout_ns == 0 ? 0 : (timeout_ns - 1) / 1000000 + 1;
    if (ms > 1000000000) ms = 1000000000;
#if defined(_WIN32)
    int n = WSAPoll(p, (ULONG)count, (INT)ms);
#else
    int n = poll(p, (nfds_t)count, (int)ms);
#endif
    if (n < 0 && INTERRUPTED(last_error())) return;
    /* errors count as ready: the operation says what they are */
    for (int64_t i = 0; i < count; i++) items[i].ready = n < 0 || p[i].revents != 0;
}

/* ---- the sockets of the program: an id never means another socket, even after it is closed ---- */
typedef struct { Socket socket; int64_t generation, timeout; int open, ended; Text buffer; } Entry;
static Entry *entries;
static int64_t entry_count;
static unsigned operations;

static Entry *find(int64_t id) {
    int64_t i = (id & 0xFFFFFFFF) - 1;
    if (id <= 0 || i < 0 || i >= entry_count || !entries[i].open || entries[i].generation != id >> 32) return NULL;
    return &entries[i];
}
static int64_t keep(Socket s) {
    int64_t i = 0;
    while (i < entry_count && entries[i].open) i++;
    if (i == entry_count) {
        int64_t more = entry_count ? entry_count * 2 : 16;
        entries = realloc(entries, (size_t)more * sizeof *entries);
        if (!entries) be_die_error("out of memory");
        memset(entries + entry_count, 0, (size_t)(more - entry_count) * sizeof *entries);
        entry_count = more;
    }
    Entry *e = &entries[i];
    e->socket = s;
    e->generation++;
    e->timeout = -1;
    e->open = 1;
    e->ended = 0;
    e->buffer.length = 0;
    return e->generation << 32 | (i + 1);
}
static int64_t closed(void) {
    set(&problem, "the connection is closed");
    return 0;
}
void be_net_close(int64_t id) {
    Entry *e = find(id);
    if (!e) return;
    be_wake_system((int64_t)e->socket);
    close_socket(e->socket);
    e->open = 0;
    free(e->buffer.at);
    memset(&e->buffer, 0, sizeof e->buffer);
}
int64_t be_net_is_open(int64_t id) { return find(id) != NULL; }
void be_net_set_timeout(int64_t id, int64_t ms) {
    Entry *e = find(id);
    if (e) e->timeout = ms > 0 ? ms : -1;
}
/* 1 if the socket is ready and still open */
static int64_t wait_for(int64_t id, int writing) {
    Entry *e = find(id);
    if (!e) return closed();
    int64_t r = be_wait_system((int64_t)e->socket, writing, e->timeout);
    if (r < 0 || !find(id)) return closed();
    if (r == 0) {
        set(&problem, "timed out");
        return 0;
    }
    return 1;
}
/* what never has to wait also gives the turn, now and then */
static void count_operation(void) {
    if (++operations % 32 == 0) be_yield();
}

static void start(void) {
    static int started;
    if (started) return;
    started = 1;
#if defined(_WIN32)
    WSADATA d;
    if (WSAStartup(MAKEWORD(2, 2), &d) != 0) be_die_error("the network is not available");
#endif
    be_set_poller(poll_sockets);
}
static Socket open_socket(int family, int kind) {
    Socket s = socket(family, kind, 0);
    if (s == NO_SOCKET) return s;
#if defined(_WIN32)
    SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0);
#else
    fcntl(s, F_SETFD, FD_CLOEXEC);
#endif
    return s;
}
static void prepare(Socket s, int is_tcp) {
#if defined(_WIN32)
    u_long on = 1;
    ioctlsocket(s, FIONBIO, &on);
#else
    fcntl(s, F_SETFL, fcntl(s, F_GETFL) | O_NONBLOCK);
#endif
    int yes = 1;
#if defined(SO_NOSIGPIPE)
    setsockopt(s, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
#endif
    if (is_tcp) setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char *)&yes, sizeof yes);
}

static void add_address(Text *t, const struct sockaddr *a, Length n) {
    char host[128], port[16];
    if (getnameinfo(a, n, host, sizeof host, port, sizeof port, NI_NUMERICHOST | NI_NUMERICSERV) != 0) {
        set(t, "");
        return;
    }
    int v6 = a->sa_family == AF_INET6;
    set(t, v6 ? "[" : "");
    add(t, host, strlen(host));
    add(t, v6 ? "]:" : ":", v6 ? 2 : 1);
    add(t, port, strlen(port));
}
/* 0 the own address, 1 the one of the other side */
void be_net_address(int64_t id, int64_t peer) {
    struct sockaddr_storage a;
    Length n = sizeof a;
    Entry *e = find(id);
    set(&text, "");
    if (!e || (peer ? getpeername(e->socket, (struct sockaddr *)&a, &n) : getsockname(e->socket, (struct sockaddr *)&a, &n)) != 0) return;
    add_address(&text, (struct sockaddr *)&a, n);
}

/* ---- names: getaddrinfo stops its thread, so it is another one ---- */
typedef struct { char *host, *port; struct addrinfo hints, *found; int result; volatile int done; } Lookup;
#if defined(_WIN32)
static DWORD WINAPI look_up(LPVOID p) {
    Lookup *l = p;
    l->result = getaddrinfo(l->host, l->port, &l->hints, &l->found);
    InterlockedExchange((volatile LONG *)&l->done, 1);
    return 0;
}
static int in_thread(Lookup *l) {
    HANDLE t = CreateThread(NULL, 0, look_up, l, 0, NULL);
    if (t) CloseHandle(t);
    return t != NULL;
}
static int is_done(Lookup *l) { return InterlockedCompareExchange((volatile LONG *)&l->done, 0, 0); }
#else
static void *look_up(void *p) {
    Lookup *l = p;
    l->result = getaddrinfo(l->host, l->port, &l->hints, &l->found);
    __atomic_store_n(&l->done, 1, __ATOMIC_RELEASE);
    return NULL;
}
static int in_thread(Lookup *l) {
    pthread_t t;
    if (pthread_create(&t, NULL, look_up, l) != 0) return 0;
    pthread_detach(t);
    return 1;
}
static int is_done(Lookup *l) { return __atomic_load_n(&l->done, __ATOMIC_ACQUIRE); }
#endif

static struct addrinfo *addresses(const char *host, const char *port, int kind, int passive, const char *what) {
    start();
    Lookup l = {0};
    l.hints.ai_socktype = kind;
    l.hints.ai_flags = AI_NUMERICHOST | (passive ? AI_PASSIVE : 0);
    if (!*host) l.hints.ai_family = AF_INET;
    if (getaddrinfo(*host ? host : NULL, port, &l.hints, &l.found) == 0) return l.found;
    l.hints.ai_flags &= ~AI_NUMERICHOST;
    /* the strings of the caller stay: its task is the one that waits */
    l.host = (char *)host;
    l.port = (char *)port;
    Lookup *shared = malloc(sizeof l);
    if (!shared) be_die_error("out of memory");
    *shared = l;
    if (!in_thread(shared)) look_up(shared);
    for (int64_t ms = 1; !is_done(shared); ms = ms < 10 ? ms + 1 : 10) be_sleep_ms(ms);
    l = *shared;
    free(shared);
    if (l.result == 0) return l.found;
#if defined(_WIN32)
    fail_code(what, l.result);
#else
    fail(what, gai_strerror(l.result));
#endif
    return NULL;
}

/* "host:port" or "[::1]:port"; without a host, every address of the machine */
static struct addrinfo *parse(const char *address, int kind, int passive) {
    const char *colon = strrchr(address, ':');
    char host[256], port[8];
    size_t n = colon ? (size_t)(colon - address) : 0, digits = colon ? strspn(colon + 1, "0123456789") : 0;
    const char *from = address;
    int brackets = n >= 2 && address[0] == '[' && address[n - 1] == ']';
    if (brackets) from++, n -= 2;
    int ok = colon && digits && digits < 6 && !colon[1 + digits] && atoi(colon + 1) <= 65535 && n < sizeof host && (n || passive);
    if (ok && !brackets && memchr(from, ':', n)) ok = 0;
    if (!ok) {
        fail(*address ? address : "\"\"", "is not an address: use host:port");
        return NULL;
    }
    memcpy(host, from, n);
    host[n] = 0;
    memcpy(port, colon + 1, digits + 1);
    return addresses(host, port, kind, passive, address);
}

static int64_t bind_to(const char *address, int kind) {
    struct addrinfo *all = parse(address, kind, 1);
    if (!all) return 0;
    int code = 0;
    for (struct addrinfo *a = all; a; a = a->ai_next) {
        Socket s = open_socket(a->ai_family, kind);
        if (s == NO_SOCKET) { code = last_error(); continue; }
        int yes = 1;
#if defined(_WIN32)
        setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (const char *)&yes, sizeof yes);
#else
        if (kind == SOCK_STREAM) setsockopt(s, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
#endif
        if (bind(s, a->ai_addr, (Length)a->ai_addrlen) == 0 && (kind != SOCK_STREAM || listen(s, 1024) == 0)) {
            prepare(s, 0);
            freeaddrinfo(all);
            return keep(s);
        }
        code = last_error();
        close_socket(s);
    }
    freeaddrinfo(all);
    return fail_code(address, code);
}
int64_t be_net_listen(const char *address) { return bind_to(address, SOCK_STREAM); }
int64_t be_net_bind(const char *address) { return bind_to(address, SOCK_DGRAM); }

int64_t be_net_accept(int64_t id) {
    count_operation();
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        Socket s = accept(e->socket, NULL, NULL);
        if (s != NO_SOCKET) {
#if defined(_WIN32)
            SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0);
#else
            fcntl(s, F_SETFD, FD_CLOEXEC);
#endif
            prepare(s, 1);
            return keep(s);
        }
        int code = last_error();
        if (WOULD_BLOCK(code)) {
            if (!wait_for(id, 0)) return 0;
            continue;
        }
        /* the other side gave up before */
#if defined(_WIN32)
        if (code == WSAECONNRESET || INTERRUPTED(code)) continue;
#else
        if (code == ECONNABORTED || INTERRUPTED(code)) continue;
#endif
        return fail_code("accept", code);
    }
}

int64_t be_net_connect(const char *address, int64_t ms) {
    struct addrinfo *all = parse(address, SOCK_STREAM, 0);
    if (!all) return 0;
    int64_t ok = 0;
    for (struct addrinfo *a = all; a && !ok; a = a->ai_next) {
        Socket s = open_socket(a->ai_family, SOCK_STREAM);
        if (s == NO_SOCKET) { fail_code(address, last_error()); continue; }
        prepare(s, 1);
        int code = 0;
        if (connect(s, a->ai_addr, (Length)a->ai_addrlen) != 0) {
            code = last_error();
            if (IN_PROGRESS(code)) {
                code = 0;
                if (be_wait_system((int64_t)s, 1, ms > 0 ? ms : -1) == 0) {
                    fail(address, "timed out");
                    close_socket(s);
                    continue;
                }
                Length n = sizeof code;
                if (getsockopt(s, SOL_SOCKET, SO_ERROR, (char *)&code, &n) != 0) code = last_error();
            }
        }
        if (code) {
            fail_code(address, code);
            close_socket(s);
            continue;
        }
        ok = keep(s);
    }
    freeaddrinfo(all);
    return ok;
}

int64_t be_net_write(int64_t id, const char *data) {
    count_operation();
    for (size_t n = strlen(data); n;) {
        Entry *e = find(id);
        if (!e) return closed();
        int64_t sent = send(e->socket, data, n > 1 << 20 ? 1 << 20 : (int)n, MSG_NOSIGNAL);
        if (sent >= 0) {
            data += sent;
            n -= (size_t)sent;
            continue;
        }
        int code = last_error();
        if (INTERRUPTED(code)) continue;
        if (!WOULD_BLOCK(code)) return fail_code("write", code);
        if (!wait_for(id, 1)) return 0;
    }
    return find(id) ? 1 : closed();
}
/* nothing more will be written: the other side sees the end */
void be_net_finish(int64_t id) {
    Entry *e = find(id);
#if defined(_WIN32)
    if (e) shutdown(e->socket, SD_SEND);
#else
    if (e) shutdown(e->socket, SHUT_WR);
#endif
}

/* more bytes to the buffer: 1; 2 at the end; 0 a problem */
static int64_t receive_more(int64_t id) {
    static char bytes[65536];
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        if (e->ended) return 2;
        int64_t n = recv(e->socket, bytes, sizeof bytes, 0);
        if (n > 0) {
            add(&e->buffer, bytes, (size_t)n);
            return 1;
        }
        if (n == 0) {
            e->ended = 1;
            return 2;
        }
        int code = last_error();
        if (INTERRUPTED(code)) continue;
        if (!WOULD_BLOCK(code)) return fail_code("read", code);
        if (!wait_for(id, 0)) return 0;
    }
}
/* the first `n` bytes of the buffer are the result, and `skip` more are left out */
static int64_t take(int64_t id, size_t n, size_t skip) {
    Entry *e = find(id);
    Text *b = &e->buffer;
    if (n && memchr(b->at, 0, n)) return fail("read", "it is not text: it has a zero byte");
    text.length = 0;
    add(&text, n ? b->at : "", n);
    size_t used = n + skip;
    if (used) memmove(b->at, b->at + used, b->length - used);
    b->length -= used;
    return 1;
}
/* the bytes that do not end in the middle of a character */
static size_t whole_characters(const Text *b) {
    size_t n = b->length, back = 0;
    while (back < 3 && back < n && ((unsigned char)b->at[n - 1 - back] & 0xC0) == 0x80) back++;
    if (back == n) return n;
    unsigned char first = (unsigned char)b->at[n - 1 - back];
    size_t needs = first >= 0xF0 ? 4 : first >= 0xE0 ? 3 : first >= 0xC0 ? 2 : 1;
    return needs > back + 1 ? n - 1 - back : n;
}

/* 1 text, 2 the end, 0 a problem */
int64_t be_net_read(int64_t id) {
    count_operation();
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        size_t n = e->ended ? e->buffer.length : whole_characters(&e->buffer);
        if (n) return take(id, n, 0);
        if (e->ended) return 2;
        if (!receive_more(id)) return 0;
    }
}
#define LONGEST_LINE (16 * 1024 * 1024)
int64_t be_net_read_line(int64_t id) {
    count_operation();
    for (size_t seen = 0;;) {
        Entry *e = find(id);
        if (!e) return closed();
        Text *b = &e->buffer;
        if (seen > b->length) seen = 0; /* another task read from it meanwhile */
        const char *end = b->length > seen ? memchr(b->at + seen, '\n', b->length - seen) : NULL;
        if (end) {
            size_t n = (size_t)(end - b->at);
            int cr = n && b->at[n - 1] == '\r';
            return take(id, n - (size_t)cr, 1 + (size_t)cr);
        }
        if (e->ended) return b->length ? take(id, b->length, 0) : 2;
        if (b->length > LONGEST_LINE) return fail("read", "the line is too long");
        seen = b->length;
        if (!receive_more(id)) return 0;
    }
}
int64_t be_net_read_bytes(int64_t id, int64_t n) {
    count_operation();
    if (n < 0) return fail("read", "a negative number of bytes");
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        if (e->buffer.length >= (size_t)n) return take(id, (size_t)n, 0);
        if (e->ended) return fail("read", "the connection ended before");
        if (!receive_more(id)) return 0;
    }
}
int64_t be_net_read_all(int64_t id) {
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        if (e->ended) return take(id, e->buffer.length, 0);
        if (!receive_more(id)) return 0;
    }
}

/* ---- UDP ---- */
int64_t be_net_send(int64_t id, const char *address, const char *data) {
    count_operation();
    struct addrinfo *a = parse(address, SOCK_DGRAM, 0);
    if (!a) return 0;
    int64_t ok = 0;
    for (;;) {
        Entry *e = find(id);
        if (!e) { closed(); break; }
        if (sendto(e->socket, data, (int)strlen(data), MSG_NOSIGNAL, a->ai_addr, (Length)a->ai_addrlen) >= 0) { ok = 1; break; }
        int code = last_error();
        if (INTERRUPTED(code)) continue;
        if (!WOULD_BLOCK(code)) { fail_code(address, code); break; }
        if (!wait_for(id, 1)) break;
    }
    freeaddrinfo(a);
    return ok;
}
int64_t be_net_receive(int64_t id) {
    static char bytes[65536];
    count_operation();
    for (;;) {
        Entry *e = find(id);
        if (!e) return closed();
        struct sockaddr_storage from;
        Length size = sizeof from;
        int64_t n = recvfrom(e->socket, bytes, sizeof bytes, 0, (struct sockaddr *)&from, &size);
        if (n >= 0) {
            if (memchr(bytes, 0, (size_t)n)) return fail("receive", "it is not text: it has a zero byte");
            text.length = 0;
            add(&text, bytes, (size_t)n);
            add_address(&sender, (struct sockaddr *)&from, size);
            return 1;
        }
        int code = last_error();
        if (INTERRUPTED(code)) continue;
#if defined(_WIN32)
        if (code == WSAECONNRESET) continue; /* an earlier `send` found nobody */
#endif
        if (!WOULD_BLOCK(code)) return fail_code("receive", code);
        if (!wait_for(id, 0)) return 0;
    }
}

/* the addresses of a name, one per line */
int64_t be_net_resolve(const char *host) {
    if (!*host) return fail("resolve", "there is no name");
    struct addrinfo *all = addresses(host, "0", SOCK_STREAM, 0, host);
    if (!all) return 0;
    set(&text, "");
    for (struct addrinfo *a = all; a; a = a->ai_next) {
        char name[128];
        if (getnameinfo(a->ai_addr, (Length)a->ai_addrlen, name, sizeof name, NULL, 0, NI_NUMERICHOST) != 0) continue;
        add(&text, name, strlen(name));
        add(&text, "\n", 1);
    }
    freeaddrinfo(all);
    return 1;
}
/* the next line of `text`, for the list of `resolve` */
int64_t be_net_next_line(void) {
    static Text rest;
    static size_t at;
    if (!at) { set(&rest, text.at); }
    const char *end = strchr(rest.at + at, '\n');
    if (!end) { at = 0; return 0; }
    text.length = 0;
    add(&text, rest.at + at, (size_t)(end - rest.at) - at);
    at = (size_t)(end - rest.at) + 1;
    return 1;
}
