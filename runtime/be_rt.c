/* BÊ runtime. Linked into every executable and into the JIT.
 * All values that cross the boundary are int64, double or pointer.
 * Each `String` has one owner in the program, which frees it with be_str_drop. */
/* what the system headers show: before any of them */
#define _XOPEN_SOURCE 700
#define _DARWIN_C_SOURCE 1
#define _DEFAULT_SOURCE 1
#define _CRT_SECURE_NO_WARNINGS 1
#define __USE_MINGW_ANSI_STDIO 1
#if defined(__APPLE__)
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
#endif
#include <errno.h>
#include <inttypes.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN 1
#define NOMINMAX 1
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#else
#include <signal.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
#endif
/* so that valgrind knows there are several stacks; without the header, does nothing */
#if defined(__has_include)
#if __has_include(<valgrind/valgrind.h>)
#include <valgrind/valgrind.h>
#endif
#endif
#ifndef VALGRIND_STACK_REGISTER
#define VALGRIND_STACK_REGISTER(low, high) 0
#define VALGRIND_STACK_DEREGISTER(id) ((void)(id))
#endif

#if defined(_WIN32)
/* The output is the same on every system: "\n" alone, and UTF-8 also in the console. */
static UINT console_before;
static void restore_console(void) { SetConsoleOutputCP(console_before); }
__attribute__((constructor)) static void prepare_output(void) {
    _setmode(_fileno(stdout), _O_BINARY);
    _setmode(_fileno(stderr), _O_BINARY);
    console_before = GetConsoleOutputCP();
    if (console_before && console_before != CP_UTF8 && SetConsoleOutputCP(CP_UTF8)) atexit(restore_console);
}
#endif

void be_flush(void) { fflush(stdout); }

static void die(const char *msg) {
    fflush(stdout);
    fprintf(stderr, "error: %s\n", msg);
    exit(1);
}

/* 0 division by zero, 1 overflow, 2 negative exponent */
void be_panic(int64_t code) {
    die(code == 0 ? "division by zero"
        : code == 1 ? "integer overflow"
        : "negative integer exponent in '**' (use float)");
}

/* live `String`s; BE_MEMCHECK=1 shows the total at the end of the program */
static long live;

/* All runtime blocks are in a list: that is how whatever the tasks discarded at
 * the end of the program still held is reclaimed. The header takes 16 bytes,
 * so as not to change the alignment. */
typedef struct Block {
    struct Block *prior, *later;
} Block;
static Block blocks = {&blocks, &blocks};

static void link_block(Block *b) {
    b->prior = &blocks;
    b->later = blocks.later;
    blocks.later->prior = b;
    blocks.later = b;
}
static void unlink_block(Block *b) {
    b->prior->later = b->later;
    b->later->prior = b->prior;
}
static void *rt_malloc(size_t n) {
    Block *b = malloc(sizeof *b + n);
    if (!b) return NULL;
    link_block(b);
    return b + 1;
}
static void *rt_calloc(size_t count, size_t size) {
    if (size && count > SIZE_MAX / size) return NULL;
    void *p = rt_malloc(count * size);
    if (p) memset(p, 0, count * size);
    return p;
}
static void rt_free(void *p) {
    if (!p) return;
    Block *b = (Block *)p - 1;
    unlink_block(b);
    free(b);
}
static void *rt_realloc(void *p, size_t n) {
    if (!p) return rt_malloc(n);
    Block *b = (Block *)p - 1;
    unlink_block(b);
    Block *moved = realloc(b, sizeof *b + n);
    link_block(moved ? moved : b);
    return moved ? moved + 1 : NULL;
}

static char *alloc(size_t n) {
    char *p = rt_malloc(n);
    if (!p) die("out of memory");
    live++;
    return p;
}

static const char *copy(const char *s) {
    size_t n = strlen(s) + 1;
    return memcpy(alloc(n), s, n);
}

/* Fogu's format: the shortest representation that reads back as the same value, always with
 * a decimal part; exponent only from 1e21 up or below 1e-6. */
static void format_float(double v, char *out) {
    if (isnan(v)) { strcpy(out, "NaN"); return; }
    if (isinf(v)) { strcpy(out, v > 0 ? "inf" : "-inf"); return; }
    if (v == 0) { strcpy(out, signbit(v) ? "-0.0" : "0.0"); return; }
    char e[40];
    for (int p = 0; p <= 16; p++) {
        snprintf(e, sizeof e, "%.*e", p, v);
        if (strtod(e, NULL) == v) break;
    }
    char digits[24];
    int nd = 0;
    char *s = e;
    if (*s == '-') { *out++ = '-'; s++; }
    for (; *s != 'e'; s++)
        if (*s != '.') digits[nd++] = *s;
    int ex = atoi(s + 1);
    while (nd > 1 && digits[nd - 1] == '0') nd--;
    if (ex >= 21 || ex < -6) {
        *out++ = digits[0];
        if (nd > 1) {
            *out++ = '.';
            memcpy(out, digits + 1, nd - 1);
            out += nd - 1;
        }
        sprintf(out, "e%d", ex);
    } else if (ex < 0) {
        *out++ = '0';
        *out++ = '.';
        for (int i = -1; i > ex; i--) *out++ = '0';
        memcpy(out, digits, nd);
        out[nd] = 0;
    } else {
        for (int i = 0; i <= ex; i++) *out++ = i < nd ? digits[i] : '0';
        *out++ = '.';
        if (ex + 1 >= nd) *out++ = '0';
        else for (int i = ex + 1; i < nd; i++) *out++ = digits[i];
        *out = 0;
    }
}

void be_print_int(int64_t v) { printf("%" PRId64, v); }
void be_print_float(double v) { char b[64]; format_float(v, b); fputs(b, stdout); }
void be_print_bool(int64_t v) { fputs(v ? "true" : "false", stdout); }
void be_print_str(const char *s) { fputs(s, stdout); }
void be_print_space(void) { putchar(' '); }
/* 1 once a task has existed: the overflow handler cannot use stdio,
 * so each line goes out immediately */
static int tasks_started;

void be_print_newline(void) {
    putchar('\n');
    if (tasks_started) fflush(stdout);
}

const char *be_str_concat(const char *a, const char *b) {
    size_t la = strlen(a), lb = strlen(b);
    char *r = alloc(la + lb + 1);
    memcpy(r, a, la);
    memcpy(r + la, b, lb + 1);
    return r;
}

/* <0, 0 or >0; UTF-8 byte order matches code point order */
int64_t be_str_cmp(const char *a, const char *b) {
    int r = strcmp(a, b);
    return r < 0 ? -1 : r > 0;
}

int64_t be_str_len(const char *s) {
    int64_t n = 0;
    for (; *s; s++) n += ((unsigned char)*s & 0xC0) != 0x80;
    return n;
}

const char *be_int_to_str(int64_t v) {
    char b[32];
    snprintf(b, sizeof b, "%" PRId64, v);
    return copy(b);
}
const char *be_float_to_str(double v) { char b[64]; format_float(v, b); return copy(b); }
const char *be_bool_to_str(int64_t v) { return copy(v ? "true" : "false"); }

const char *be_str_copy(const char *s) { return copy(s); }
/* value of a `String` that was already moved */
const char *be_str_none(void) { return NULL; }
void be_str_drop(const char *s) {
    if (s) {
        live--;
        rt_free((void *)s);
    }
}
/* Errors: an `error` is the message itself (a String) or nil. A function that
 * returns (T, error) leaves the error here, and the caller collects it right after. */
static _Thread_local const char *pending_error;
void be_err_set(const char *e) { pending_error = e; }
const char *be_err_take(void) {
    const char *e = pending_error;
    pending_error = NULL;
    return e;
}
const char *be_error_message(const char *e) {
    if (!e) die("nil error has no message");
    return e;
}
const char *be_error_text(const char *e) {
    if (!e) return copy("nil");
    size_t n = strlen(e);
    char *r = alloc(n + 8);
    memcpy(r, "error: ", 7);
    memcpy(r + 7, e, n + 1);
    return r;
}
void be_print_error(const char *e) {
    if (e) printf("error: %s", e);
    else fputs("nil", stdout);
}
void be_die_error(const char *e) { die(e); }

/* variable whose address is used */
int64_t be_cell_new(void) {
    int64_t *c = (int64_t *)alloc(sizeof *c);
    *c = 0;
    return (int64_t)(intptr_t)c;
}
void be_cell_drop(int64_t c) { be_str_drop((const char *)(intptr_t)c); }
/* copy of a copyable `T?` (a cell, or 0 for nil) and of a `String?` */
int64_t be_opt_copy(int64_t c) {
    if (!c) return 0;
    int64_t r = be_cell_new();
    *(int64_t *)(intptr_t)r = *(const int64_t *)(intptr_t)c;
    return r;
}
const char *be_str_maybe_copy(const char *s) { return s ? copy(s) : NULL; }

/* a struct: a block of `n` 8-byte fields */
int64_t be_struct_new(int64_t n) {
    size_t bytes = (size_t)(n > 0 ? n : 1) * sizeof(int64_t);
    char *p = alloc(bytes);
    memset(p, 0, bytes);
    return (int64_t)(intptr_t)p;
}
void be_struct_drop(int64_t p) { be_str_drop((const char *)(intptr_t)p); }

/* list or array: 8-byte elements */
typedef struct {
    int64_t len, cap;
    int64_t *data;
} BeList;

static BeList *list(int64_t h) { return (BeList *)(intptr_t)h; }

static void list_reserve(BeList *l, int64_t cap) {
    int64_t *d = rt_realloc(l->data, (size_t)cap * sizeof *d);
    if (!d) die("out of memory");
    l->data = d;
    l->cap = cap;
}

int64_t be_list_new(int64_t cap) {
    BeList *l = (BeList *)alloc(sizeof *l);
    l->len = l->cap = 0;
    l->data = NULL;
    if (cap > 0) list_reserve(l, cap);
    return (int64_t)(intptr_t)l;
}

/* appends a slot and returns its address */
int64_t be_list_grow(int64_t h) {
    BeList *l = list(h);
    if (l->len == l->cap) list_reserve(l, l->cap ? l->cap * 2 : 4);
    l->data[l->len] = 0;
    return (int64_t)(intptr_t)&l->data[l->len++];
}

/* negative indices count from the end */
int64_t be_list_at(int64_t h, int64_t i) {
    BeList *l = list(h);
    int64_t k = i < 0 ? i + l->len : i;
    if (k < 0 || k >= l->len) {
        char b[96];
        snprintf(b, sizeof b, "index %" PRId64 " out of bounds (length %" PRId64 ")", i, l->len);
        die(b);
    }
    return (int64_t)(intptr_t)&l->data[k];
}

int64_t be_list_pop(int64_t h) {
    BeList *l = list(h);
    if (!l->len) die("pop from an empty list");
    return (int64_t)(intptr_t)&l->data[--l->len];
}

int64_t be_list_len(int64_t h) { return list(h)->len; }

void be_list_free(int64_t h) {
    rt_free(list(h)->data);
    be_str_drop((const char *)list(h));
}

/* map: entries in insertion order and a hash index on top */
typedef struct {
    int64_t len, cap;
    int64_t *keys, *values;
    int64_t *index; /* position + 1; 0 = free */
    int64_t slots;
    int64_t text;   /* the keys are text, copied by the map */
    int64_t removed;
} BeMap;

static BeMap *map(int64_t h) { return (BeMap *)(intptr_t)h; }
static const char *as_text(int64_t k) { return (const char *)(intptr_t)k; }

static uint64_t map_hash(const BeMap *m, int64_t k) {
    uint64_t h = (uint64_t)k;
    if (m->text) {
        h = 1469598103934665603ULL;
        for (const char *s = as_text(k); *s; s++) h = (h ^ (unsigned char)*s) * 1099511628211ULL;
        return h;
    }
    h ^= h >> 33;
    h *= 0xff51afd7ed558ccdULL;
    return h ^ (h >> 33);
}

static int64_t map_position(const BeMap *m, int64_t k) {
    if (!m->slots) return -1;
    for (uint64_t i = map_hash(m, k) & (uint64_t)(m->slots - 1);; i = (i + 1) & (uint64_t)(m->slots - 1)) {
        int64_t p = m->index[i] - 1;
        if (p < 0) return -1;
        if (m->text ? !strcmp(as_text(m->keys[p]), as_text(k)) : m->keys[p] == k) return p;
    }
}

static void map_link(BeMap *m, int64_t p) {
    uint64_t i = map_hash(m, m->keys[p]) & (uint64_t)(m->slots - 1);
    while (m->index[i]) i = (i + 1) & (uint64_t)(m->slots - 1);
    m->index[i] = p + 1;
}

static void map_rebuild(BeMap *m, int64_t slots) {
    rt_free(m->index);
    m->index = rt_calloc((size_t)slots, sizeof *m->index);
    if (!m->index) die("out of memory");
    m->slots = slots;
    for (int64_t p = 0; p < m->len; p++) map_link(m, p);
}

int64_t be_map_new(int64_t text) {
    BeMap *m = (BeMap *)alloc(sizeof *m);
    memset(m, 0, sizeof *m);
    m->text = text;
    return (int64_t)(intptr_t)m;
}

/* address of the key's value, or 0 */
int64_t be_map_find(int64_t h, int64_t k) {
    int64_t p = map_position(map(h), k);
    return p < 0 ? 0 : (int64_t)(intptr_t)&map(h)->values[p];
}

int64_t be_map_at(int64_t h, int64_t k) {
    int64_t a = be_map_find(h, k);
    if (!a) {
        char b[160];
        if (map(h)->text) snprintf(b, sizeof b, "key '%.100s' not found", as_text(k));
        else snprintf(b, sizeof b, "key %" PRId64 " not found", k);
        die(b);
    }
    return a;
}

int64_t be_map_put(int64_t h, int64_t k) {
    BeMap *m = map(h);
    int64_t p = map_position(m, k);
    if (p < 0) {
        if (m->len == m->cap) {
            int64_t cap = m->cap ? m->cap * 2 : 4;
            int64_t *keys = rt_realloc(m->keys, (size_t)cap * sizeof *keys);
            if (!keys) die("out of memory");
            m->keys = keys;
            int64_t *values = rt_realloc(m->values, (size_t)cap * sizeof *values);
            if (!values) die("out of memory");
            m->values = values;
            m->cap = cap;
        }
        p = m->len++;
        m->keys[p] = m->text ? (int64_t)(intptr_t)copy(as_text(k)) : k;
        m->values[p] = 0;
        if (m->len * 2 >= m->slots) map_rebuild(m, m->slots ? m->slots * 2 : 8);
        else map_link(m, p);
    }
    return (int64_t)(intptr_t)&m->values[p];
}

/* removes the key; returns the address of a copy of the removed value, or 0 */
int64_t be_map_remove(int64_t h, int64_t k) {
    BeMap *m = map(h);
    int64_t p = map_position(m, k);
    if (p < 0) return 0;
    m->removed = m->values[p];
    if (m->text) be_str_drop(as_text(m->keys[p]));
    size_t after = (size_t)(m->len - p - 1) * sizeof(int64_t);
    memmove(&m->keys[p], &m->keys[p + 1], after);
    memmove(&m->values[p], &m->values[p + 1], after);
    m->len--;
    map_rebuild(m, m->slots);
    return (int64_t)(intptr_t)&m->removed;
}

int64_t be_map_len(int64_t h) { return map(h)->len; }

static int64_t map_check(const BeMap *m, int64_t i) {
    if (i < 0 || i >= m->len) die("the map changed during iteration");
    return i;
}
int64_t be_map_key_addr(int64_t h, int64_t i) { return (int64_t)(intptr_t)&map(h)->keys[map_check(map(h), i)]; }
int64_t be_map_value_addr(int64_t h, int64_t i) { return (int64_t)(intptr_t)&map(h)->values[map_check(map(h), i)]; }

void be_map_free(int64_t h) {
    BeMap *m = map(h);
    if (m->text)
        for (int64_t p = 0; p < m->len; p++) be_str_drop(as_text(m->keys[p]));
    rt_free(m->keys);
    rt_free(m->values);
    rt_free(m->index);
    be_str_drop((const char *)m);
}

/* `String(p)` of a `*u8` coming from C */
const char *be_str_from_ptr(int64_t p) {
    if (!p) die("nil pointer");
    return copy((const char *)(intptr_t)p);
}

static long discard_tasks(void);

/* end of the main program */
void be_mem_report(void) {
    long tasks = discard_tasks();
    if (tasks && getenv("BE_MEMCHECK")) {
        fflush(stdout);
        fprintf(stderr, "be: reclaimed %ld values of %ld discarded tasks\n", live, tasks);
    }
    if (tasks) {
        while (blocks.later != &blocks) rt_free(blocks.later + 1);
        live = 0;
    }
    if (getenv("BE_MEMCHECK")) {
        fflush(stdout);
        fprintf(stderr, "be: %ld strings live\n", live);
    }
}

static void cannot_convert(const char *s, const char *to) {
    char b[256];
    snprintf(b, sizeof b, "cannot convert '%.180s' to %s", s, to);
    die(b);
}

int64_t be_str_to_int(const char *s) {
    char *end;
    errno = 0;
    long long v = strtoll(s, &end, 10);
    while (*end == ' ') end++;
    if (end == s || *end || errno) cannot_convert(s, "int");
    return v;
}

double be_str_to_float(const char *s) {
    char *end;
    double v = strtod(s, &end);
    while (*end == ' ') end++;
    if (end == s || *end) cannot_convert(s, "float");
    return v;
}

int64_t be_float_to_int(double v) {
    if (!(v >= -9223372036854775808.0 && v < 9223372036854775808.0))
        die("float out of int range");
    return (int64_t)v;
}

int64_t be_ipow(int64_t base, int64_t exp) {
    if (exp < 0) be_panic(2);
    int64_t r = 1;
    while (exp > 0) {
        if ((exp & 1) && __builtin_mul_overflow(r, base, &r)) be_panic(1);
        exp >>= 1;
        if (exp > 0 && __builtin_mul_overflow(base, base, &base)) be_panic(1);
    }
    return r;
}

double be_fpow(double a, double b) { return pow(a, b); }
double be_fmod(double a, double b) { return fmod(a, b); }

void be_print_uint(int64_t v) { printf("%" PRIu64, (uint64_t)v); }

/* encodes a scalar value as UTF-8 */
static void utf8(int64_t c, char *o) {
    if (c < 0x80) {
        *o++ = (char)c;
    } else if (c < 0x800) {
        *o++ = (char)(0xC0 | (c >> 6));
        *o++ = (char)(0x80 | (c & 63));
    } else if (c < 0x10000) {
        *o++ = (char)(0xE0 | (c >> 12));
        *o++ = (char)(0x80 | ((c >> 6) & 63));
        *o++ = (char)(0x80 | (c & 63));
    } else {
        *o++ = (char)(0xF0 | (c >> 18));
        *o++ = (char)(0x80 | ((c >> 12) & 63));
        *o++ = (char)(0x80 | ((c >> 6) & 63));
        *o++ = (char)(0x80 | (c & 63));
    }
    *o = 0;
}

void be_print_char(int64_t c) { char b[8]; utf8(c, b); fputs(b, stdout); }
const char *be_char_to_str(int64_t c) { char b[8]; utf8(c, b); return copy(b); }

/* zero is left out: strings end in NUL */
int64_t be_int_to_char(int64_t c) {
    if (c <= 0 || c > 0x10FFFF || (c >= 0xD800 && c <= 0xDFFF)) die("invalid char code");
    return c;
}

const char *be_uint_to_str(int64_t v) {
    char b[32];
    snprintf(b, sizeof b, "%" PRIu64, (uint64_t)v);
    return copy(b);
}

int64_t be_str_to_uint(const char *s) {
    char *end;
    errno = 0;
    while (*s == ' ') s++;
    unsigned long long v = strtoull(s, &end, 10);
    while (*end == ' ') end++;
    if (end == s || *end || errno || *s == '-') cannot_convert(s, "u64");
    return (int64_t)v;
}

int64_t be_float_to_uint(double v) {
    if (!(v > -1.0 && v < 18446744073709551616.0)) die("float out of u64 range");
    return (int64_t)(uint64_t)v;
}

int64_t be_upow(int64_t base, int64_t exp) {
    uint64_t b = (uint64_t)base, e = (uint64_t)exp, r = 1;
    while (e > 0) {
        if ((e & 1) && __builtin_mul_overflow(r, b, &r)) be_panic(1);
        e >>= 1;
        if (e > 0 && __builtin_mul_overflow(b, b, &b)) be_panic(1);
    }
    return (int64_t)r;
}

/* ---- tasks and channels ----------------------------------------------------
 * Tasks are cooperative and all run on the same thread, like Fogu's `fg`:
 * one runs until it waits for a channel. So there are no data races.
 * Values travel as 8 bytes; 0 is the `nil` of a closed channel. */
typedef struct Task {
#if defined(_WIN32)
    void *fiber;
#else
    void *stack_pointer; /* while another task runs; what `be_switch` keeps is there */
    void *stack;
    unsigned valgrind_id;
#endif
    void (*entry)(int64_t);
    int64_t argument;
    struct Task *next;
    struct Task *prior_task, *later_task; /* all live tasks */
} Task;

/* a waiting operation: a simple one or a `select` */
typedef struct {
    Task *task;
    int fired;
    int chosen;
    int closed;
    int64_t received;
} Op;

typedef struct Waiter {
    Op *op;
    int index;
    int64_t value;
    struct Waiter *next;
} Waiter;

typedef struct {
    int64_t *items;
    int64_t capacity, head, count, references;
    int closed;
    Waiter *receivers, *senders;
} Chan;

typedef struct Timer {
    int64_t deadline;
    Op *op;
    int index;
    struct Timer *next;
} Timer;

/* 512 KB usable, with a guard below that catches the overflow */
#define GUARD_BYTES (64 * 1024)
#define STACK_BYTES (512 * 1024 + GUARD_BYTES)

static Task main_task;
static Task *current = &main_task;
static Task *ready_head, *ready_tail, *finished;
static Timer *timers;
static Task *all_tasks;

static Chan *chan_of(int64_t c) { return (Chan *)(intptr_t)c; }

/* ---- what the tasks need from the system ---- */
static void task_body(void);

#if defined(_WIN32)
/* a fiber per task; the system puts the guard at the end of its stack */
static VOID WINAPI task_entry(LPVOID unused) {
    (void)unused;
    ULONG reserve = 16 * 1024; /* so that the handler can run after an overflow */
    SetThreadStackGuarantee(&reserve);
    task_body();
}

static int stack_new(Task *t) {
    t->fiber = CreateFiberEx(16 * 1024, STACK_BYTES, FIBER_FLAG_FLOAT_SWITCH, task_entry, NULL);
    return t->fiber != NULL;
}

static void stack_free(Task *t) { DeleteFiber(t->fiber); }

static void switch_task(Task *from, Task *to) {
    (void)from;
    SwitchToFiber(to->fiber);
}

static LONG WINAPI stack_fault(EXCEPTION_POINTERS *info) {
    if (info->ExceptionRecord->ExceptionCode == EXCEPTION_STACK_OVERFLOW && current != &main_task) {
        static const char msg[] = "error: stack overflow in a task\n";
        DWORD written;
        WriteFile(GetStdHandle(STD_ERROR_HANDLE), msg, sizeof msg - 1, &written, NULL);
        TerminateProcess(GetCurrentProcess(), 1);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}

static void watch_stacks(void) {
    main_task.fiber = ConvertThreadToFiberEx(NULL, FIBER_FLAG_FLOAT_SWITCH);
    if (!main_task.fiber) die("could not start the tasks");
    AddVectoredExceptionHandler(1, stack_fault);
}

static int64_t now_ns(void) {
    static LARGE_INTEGER frequency;
    LARGE_INTEGER t;
    if (!frequency.QuadPart) QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&t);
    return t.QuadPart / frequency.QuadPart * 1000000000 + t.QuadPart % frequency.QuadPart * 1000000000 / frequency.QuadPart;
}

static void sleep_ns(int64_t ns) {
    int64_t ms = (ns - 1) / 1000000 + 1;
    Sleep(ms > 1000000000 ? 1000000000 : (DWORD)ms);
}
#else
/* Keeps the registers that a function cannot change in the stack of this task, and takes those of the other.
 * The C library of static programs (musl) has no `swapcontext`. */
void be_switch(void **from, void *to);
#if defined(__APPLE__)
#define FUNCTION(name) ".globl _" name "\n.p2align 4\n_" name ":\n"
#else
#define FUNCTION(name) ".globl " name "\n.hidden " name "\n.type " name ", %function\n.p2align 4\n" name ":\n"
#endif
#if defined(__x86_64__)
__asm__(".text\n" FUNCTION("be_switch")
        "pushq %rbp\npushq %rbx\npushq %r12\npushq %r13\npushq %r14\npushq %r15\n"
        "subq $8, %rsp\nstmxcsr (%rsp)\nfnstcw 4(%rsp)\n"
        "movq %rsp, (%rdi)\nmovq %rsi, %rsp\n"
        "ldmxcsr (%rsp)\nfldcw 4(%rsp)\naddq $8, %rsp\n"
        "popq %r15\npopq %r14\npopq %r13\npopq %r12\npopq %rbx\npopq %rbp\nretq\n");
/* floating point control, six registers, where to return, and what a call would have left */
static void *first_stack(char *top) {
    uint64_t *at = (uint64_t *)top - 9;
    uint32_t control[2] = {0, 0};
    __asm__("stmxcsr %0\n\tfnstcw %1" : "=m"(control[0]), "=m"(control[1]));
    memset(at, 0, 9 * sizeof *at);
    memcpy(at, control, sizeof control);
    at[7] = (uint64_t)(uintptr_t)task_body;
    return at;
}
#elif defined(__aarch64__)
__asm__(".text\n" FUNCTION("be_switch")
        "sub sp, sp, #160\n"
        "stp x19, x20, [sp, #0]\nstp x21, x22, [sp, #16]\nstp x23, x24, [sp, #32]\nstp x25, x26, [sp, #48]\n"
        "stp x27, x28, [sp, #64]\nstp x29, x30, [sp, #80]\n"
        "stp d8, d9, [sp, #96]\nstp d10, d11, [sp, #112]\nstp d12, d13, [sp, #128]\nstp d14, d15, [sp, #144]\n"
        "mov x9, sp\nstr x9, [x0]\nmov sp, x1\n"
        "ldp x19, x20, [sp, #0]\nldp x21, x22, [sp, #16]\nldp x23, x24, [sp, #32]\nldp x25, x26, [sp, #48]\n"
        "ldp x27, x28, [sp, #64]\nldp x29, x30, [sp, #80]\n"
        "ldp d8, d9, [sp, #96]\nldp d10, d11, [sp, #112]\nldp d12, d13, [sp, #128]\nldp d14, d15, [sp, #144]\n"
        "add sp, sp, #160\nret\n");
static void *first_stack(char *top) {
    uint64_t *at = (uint64_t *)top - 20;
    memset(at, 0, 160);
    at[11] = (uint64_t)(uintptr_t)task_body;
    return at;
}
#else
#error "the tasks need a be_switch for this processor"
#endif

static int stack_new(Task *t) {
    t->stack = mmap(NULL, STACK_BYTES, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (t->stack == MAP_FAILED) return 0;
    /* without the guard an overflow would corrupt memory: refuse to start the task */
    if (mprotect(t->stack, GUARD_BYTES, PROT_NONE) != 0) return 0;
    t->valgrind_id = VALGRIND_STACK_REGISTER((char *)t->stack + GUARD_BYTES, (char *)t->stack + STACK_BYTES);
    t->stack_pointer = first_stack((char *)t->stack + STACK_BYTES);
    return 1;
}

static void stack_free(Task *t) {
    VALGRIND_STACK_DEREGISTER(t->valgrind_id);
    munmap(t->stack, STACK_BYTES);
}

static void switch_task(Task *from, Task *to) { be_switch(&from->stack_pointer, to->stack_pointer); }

static void stack_fault(int signal_number, siginfo_t *info, void *context) {
    (void)context;
    const char *at = (const char *)info->si_addr;
    for (Task *t = all_tasks; t; t = t->later_task) {
        if (at >= (const char *)t->stack && at < (const char *)t->stack + GUARD_BYTES) {
            static const char msg[] = "error: stack overflow in a task\n";
            if (write(2, msg, sizeof msg - 1) < 0) _exit(1);
            _exit(1);
        }
    }
    signal(signal_number, SIG_DFL); /* another fault: it repeats and terminates as before */
}

static void watch_stacks(void) {
    static char handler_stack[64 * 1024];
    stack_t alternative;
    memset(&alternative, 0, sizeof alternative);
    alternative.ss_sp = handler_stack;
    alternative.ss_size = sizeof handler_stack;
    sigaltstack(&alternative, NULL);
    struct sigaction action;
    memset(&action, 0, sizeof action);
    action.sa_sigaction = stack_fault;
    action.sa_flags = SA_SIGINFO | SA_ONSTACK;
    sigemptyset(&action.sa_mask);
    sigaction(SIGSEGV, &action, NULL);
    sigaction(SIGBUS, &action, NULL);
}

static int64_t now_ns(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (int64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static void sleep_ns(int64_t ns) {
    struct timespec d = {ns / 1000000000, ns % 1000000000};
    nanosleep(&d, NULL);
}
#endif

static void make_ready(Task *t) {
    t->next = NULL;
    if (ready_tail) ready_tail->next = t;
    else ready_head = t;
    ready_tail = t;
}

static void wake(Op *op, int index) {
    op->fired = 1;
    op->chosen = index;
    make_ready(op->task);
}

static void expire_timers(int64_t now) {
    for (Timer *t = timers; t; t = t->next)
        if (!t->op->fired && t->deadline <= now) wake(t->op, t->index);
}

/* Waiting for the system. be:net says how to ask it (`be_set_poller`): the programs that do not use
 * the network link nothing of it. */
typedef struct { int64_t handle; int writing, ready; } BePoll;
typedef struct IoWait {
    int64_t handle;
    int writing;
    Op *op;
    struct IoWait *next;
} IoWait;
static IoWait *io_waits;
static void (*poller)(BePoll *items, int64_t count, int64_t timeout_ns);

void be_set_poller(void (*p)(BePoll *, int64_t, int64_t)) { poller = p; }

/* wakes the tasks whose handle is ready; `timeout_ns` < 0 waits for one */
static void poll_system(int64_t timeout_ns) {
    static BePoll *items;
    static int64_t capacity;
    int64_t count = 0, i = 0;
    for (IoWait *w = io_waits; w; w = w->next) count++;
    if (count > capacity) {
        capacity = count * 2;
        items = realloc(items, (size_t)capacity * sizeof *items);
        if (!items) die("out of memory");
    }
    for (IoWait *w = io_waits; w; w = w->next) items[i++] = (BePoll){w->handle, w->writing, 0};
    poller(items, count, timeout_ns);
    i = 0;
    for (IoWait *w = io_waits; w; w = w->next, i++)
        if (items[i].ready && !w->op->fired) wake(w->op, 1);
}

static void destroy_task(Task *t) {
    if (t->prior_task) t->prior_task->later_task = t->later_task;
    else all_tasks = t->later_task;
    if (t->later_task) t->later_task->prior_task = t->prior_task;
    stack_free(t);
    rt_free(t);
}

static void reap(void) {
    if (finished && finished != current) {
        destroy_task(finished);
        finished = NULL;
    }
}

/* the main program has ended: the remaining tasks do not run again */
static long discard_tasks(void) {
    reap();
    long count = 0;
    while (all_tasks) {
        destroy_task(all_tasks);
        count++;
    }
    ready_head = ready_tail = NULL;
    timers = NULL;
    io_waits = NULL;
    return count;
}

/* Switches to another task; the current one is already registered somewhere (or has ended). */
static void schedule(void) {
    static unsigned turns;
    /* tasks that are always ready do not stop the others from seeing the system */
    if (io_waits && ready_head && ++turns % 16 == 0) poll_system(0);
    for (;;) {
        if (timers) expire_timers(now_ns());
        if (ready_head) break;
        int64_t next = -1;
        for (Timer *t = timers; t; t = t->next)
            if (!t->op->fired && (next < 0 || t->deadline < next)) next = t->deadline;
        if (next < 0 && !io_waits) die("deadlock: all tasks are blocked waiting on channels");
        int64_t wait = next < 0 ? -1 : next - now_ns();
        if (io_waits) {
            fflush(stdout);
            poll_system(next >= 0 && wait < 0 ? 0 : wait);
        } else if (wait > 0) {
            fflush(stdout);
            sleep_ns(wait);
        }
    }
    Task *to = ready_head, *from = current;
    ready_head = to->next;
    if (!ready_head) ready_tail = NULL;
    if (to == from) return;
    current = to;
    switch_task(from, to);
    reap();
}

static void task_body(void) {
    reap();
    current->entry(current->argument);
    finished = current;
    schedule();
}

void be_spawn(int64_t entry, int64_t argument) {
    Task *t = rt_calloc(1, sizeof *t);
    if (!t) die("out of memory: too many tasks");
    if (!tasks_started) {
        fflush(stdout); /* what was printed before the first task */
        tasks_started = 1;
        watch_stacks();
    }
    if (!stack_new(t)) die("out of memory: too many tasks");
    t->later_task = all_tasks;
    if (all_tasks) all_tasks->prior_task = t;
    all_tasks = t;
    t->entry = (void (*)(int64_t))(intptr_t)entry;
    t->argument = argument;
    /* as in Fogu, the new task runs right away, until it waits; its launcher comes next */
    Task *from = current;
    from->next = ready_head;
    ready_head = from;
    if (!ready_tail) ready_tail = from;
    current = t;
    switch_task(from, t);
    reap();
}

static Waiter *take_waiter(Waiter **queue) {
    while (*queue) {
        Waiter *w = *queue;
        *queue = w->next;
        if (!w->op->fired) return w;
    }
    return NULL;
}

static void add_waiter(Waiter **queue, Waiter *w) {
    w->next = NULL;
    while (*queue) queue = &(*queue)->next;
    *queue = w;
}

static void remove_waiter(Waiter **queue, const Waiter *w) {
    while (*queue) {
        if (*queue == w) {
            *queue = w->next;
            return;
        }
        queue = &(*queue)->next;
    }
}

int64_t be_chan_new(int64_t capacity) {
    if (capacity < 0 || capacity > (1 << 24)) die("invalid channel capacity");
    Chan *c = (Chan *)alloc(sizeof *c);
    memset(c, 0, sizeof *c);
    c->capacity = capacity;
    c->references = 1;
    if (capacity) {
        c->items = rt_malloc((size_t)capacity * sizeof *c->items);
        if (!c->items) die("out of memory");
    }
    return (int64_t)(intptr_t)c;
}

int64_t be_chan_retain(int64_t c) {
    if (c) chan_of(c)->references++;
    return c;
}

/* 1 if it was the last reference: the caller frees what was left in the buffer */
int64_t be_chan_release(int64_t c) { return c && --chan_of(c)->references == 0; }

int64_t be_chan_drain(int64_t h) {
    Chan *c = chan_of(h);
    if (!c->count) return 0;
    int64_t v = c->items[c->head];
    c->head = (c->head + 1) % c->capacity;
    c->count--;
    return v;
}

void be_chan_free(int64_t c) {
    rt_free(chan_of(c)->items);
    be_str_drop((const char *)(intptr_t)c);
}

static int try_send(Chan *c, int64_t value) {
    if (c->closed) die("send on a closed channel");
    Waiter *w = take_waiter(&c->receivers);
    if (w) {
        w->op->received = value;
        wake(w->op, w->index);
        return 1;
    }
    if (c->count < c->capacity) {
        c->items[(c->head + c->count++) % c->capacity] = value;
        return 1;
    }
    return 0;
}

static int try_receive(Chan *c, int64_t *value) {
    Waiter *w;
    if (c->count) {
        *value = c->items[c->head];
        c->head = (c->head + 1) % c->capacity;
        c->count--;
        if ((w = take_waiter(&c->senders))) {
            c->items[(c->head + c->count++) % c->capacity] = w->value;
            wake(w->op, w->index);
        }
        return 1;
    }
    if ((w = take_waiter(&c->senders))) {
        *value = w->value;
        wake(w->op, w->index);
        return 1;
    }
    *value = 0;
    return c->closed;
}

void be_chan_send(int64_t h, int64_t value) {
    Chan *c = chan_of(h);
    if (try_send(c, value)) return;
    Op op = {current, 0, 0, 0, 0};
    Waiter w = {&op, 0, value, NULL};
    add_waiter(&c->senders, &w);
    schedule();
    if (op.closed) die("send on a closed channel");
}

int64_t be_chan_receive(int64_t h) {
    Chan *c = chan_of(h);
    int64_t value;
    if (try_receive(c, &value)) return value;
    Op op = {current, 0, 0, 0, 0};
    Waiter w = {&op, 0, 0, NULL};
    add_waiter(&c->receivers, &w);
    schedule();
    return op.received;
}

void be_chan_close(int64_t h) {
    Chan *c = chan_of(h);
    if (c->closed) return;
    c->closed = 1;
    Waiter *w;
    while ((w = take_waiter(&c->receivers))) wake(w->op, w->index);
    while ((w = take_waiter(&c->senders))) {
        w->op->closed = 1;
        wake(w->op, w->index);
    }
}

/* The current task waits until the handle is ready: 1; 0 after `ms` (< 0: no limit); -1 if it was closed. */
int64_t be_wait_system(int64_t handle, int64_t writing, int64_t ms) {
    Op op = {current, 0, 0, 0, 0};
    IoWait w = {handle, (int)writing, &op, NULL};
    Timer t = {0, &op, 0, NULL};
    IoWait **end = &io_waits;
    while (*end) end = &(*end)->next;
    *end = &w;
    if (ms >= 0) {
        t.deadline = now_ns() + ms * 1000000;
        t.next = timers;
        timers = &t;
    }
    schedule();
    for (IoWait **i = &io_waits; *i; i = &(*i)->next)
        if (*i == &w) {
            *i = w.next;
            break;
        }
    for (Timer **i = &timers; ms >= 0 && *i; i = &(*i)->next)
        if (*i == &t) {
            *i = t.next;
            break;
        }
    return op.chosen;
}
/* those who wait for the handle: it is going to be closed */
void be_wake_system(int64_t handle) {
    for (IoWait *w = io_waits; w; w = w->next)
        if (w->handle == handle && !w->op->fired) wake(w->op, -1);
}
/* the other tasks have a turn */
void be_yield(void) {
    make_ready(current);
    schedule();
}
void be_sleep_ms(int64_t ms) {
    Op op = {current, 0, 0, 0, 0};
    Timer t = {now_ns() + ms * 1000000, &op, 0, timers};
    timers = &t;
    schedule();
    for (Timer **i = &timers; *i; i = &(*i)->next)
        if (*i == &t) {
            *i = t.next;
            break;
        }
}

int64_t be_chan_len(int64_t h) { return chan_of(h)->count; }

/* `select`: the cases are registered in order and then it waits */
typedef struct {
    int64_t channel, value, nanos;
    int kind; /* 0 receive, 1 send, 2 time */
    Waiter waiter;
    Timer timer;
} Case;

typedef struct {
    int64_t count, received;
    Case cases[];
} Select;

int64_t be_select_new(int64_t count) {
    Select *s = rt_calloc(1, sizeof *s + (size_t)count * sizeof(Case));
    if (!s) die("out of memory");
    s->count = count;
    return (int64_t)(intptr_t)s;
}

static void set_case(int64_t s, int64_t i, int kind, int64_t channel, int64_t value) {
    Case *c = &((Select *)(intptr_t)s)->cases[i];
    c->kind = kind;
    c->channel = channel;
    c->value = value;
    c->nanos = value;
}
void be_select_receive(int64_t s, int64_t i, int64_t c) { set_case(s, i, 0, c, 0); }
void be_select_send(int64_t s, int64_t i, int64_t c, int64_t v) { set_case(s, i, 1, c, v); }
void be_select_timeout(int64_t s, int64_t i, int64_t ns) { set_case(s, i, 2, 0, ns); }

/* the index of the case that went ahead, or -1 for `default` */
int64_t be_select_wait(int64_t h, int64_t has_default) {
    Select *s = (Select *)(intptr_t)h;
    /* sending to a closed channel is an error even if another case is ready */
    for (int64_t i = 0; i < s->count; i++)
        if (s->cases[i].kind == 1 && chan_of(s->cases[i].channel)->closed) die("send on a closed channel");
    /* the first case to test rotates: a closed channel, always ready, does not starve the others */
    static uint64_t turn;
    uint64_t first = turn++;
    for (int64_t k = 0; k < s->count; k++) {
        int64_t i = (int64_t)((first + (uint64_t)k) % (uint64_t)s->count);
        Case *c = &s->cases[i];
        if (c->kind == 0 && try_receive(chan_of(c->channel), &s->received)) return i;
        if (c->kind == 1 && try_send(chan_of(c->channel), c->value)) return i;
        if (c->kind == 2 && c->nanos <= 0) return i;
    }
    if (has_default) return -1;
    Op op = {current, 0, 0, 0, 0};
    for (int64_t i = 0; i < s->count; i++) {
        Case *c = &s->cases[i];
        if (c->kind == 2) {
            c->timer = (Timer){now_ns() + c->nanos, &op, (int)i, timers};
            timers = &c->timer;
        } else {
            c->waiter = (Waiter){&op, (int)i, c->value, NULL};
            add_waiter(c->kind ? &chan_of(c->channel)->senders : &chan_of(c->channel)->receivers, &c->waiter);
        }
    }
    schedule();
    for (int64_t i = 0; i < s->count; i++) {
        Case *c = &s->cases[i];
        if (c->kind == 2) {
            for (Timer **t = &timers; *t; t = &(*t)->next)
                if (*t == &c->timer) {
                    *t = c->timer.next;
                    break;
                }
        } else {
            remove_waiter(c->kind ? &chan_of(c->channel)->senders : &chan_of(c->channel)->receivers, &c->waiter);
        }
    }
    if (op.closed) die("send on a closed channel");
    s->received = op.received;
    return op.chosen;
}

int64_t be_select_received(int64_t s) { return ((Select *)(intptr_t)s)->received; }
void be_select_free(int64_t s) { rt_free((void *)(intptr_t)s); }

/* text channels: the same value, seen as a pointer */
void be_chan_send_s(int64_t c, const char *v) { be_chan_send(c, (int64_t)(intptr_t)v); }
const char *be_chan_receive_s(int64_t c) { return (const char *)(intptr_t)be_chan_receive(c); }
const char *be_chan_drain_s(int64_t c) { return (const char *)(intptr_t)be_chan_drain(c); }
void be_select_send_s(int64_t s, int64_t i, int64_t c, const char *v) {
    be_select_send(s, i, c, (int64_t)(intptr_t)v);
}
const char *be_select_received_s(int64_t s) { return (const char *)(intptr_t)be_select_received(s); }
