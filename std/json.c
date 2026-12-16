/* The C side of be:json (std/json.bex): reads the tokens, splits the paths and writes the text. */
#define _CRT_SECURE_NO_WARNINGS 1
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

void be_die_error(const char *message); /* runtime/be_rt.c */

typedef struct { char *at; size_t length, capacity; } Text;
static void add(Text *t, const char *s, size_t n) {
    if (t->length + n + 1 > t->capacity) {
        t->capacity = (t->length + n + 1) * 2;
        t->at = realloc(t->at, t->capacity);
        if (!t->at) be_die_error("out of memory");
    }
    memcpy(t->at + t->length, s, n);
    t->at[t->length += n] = 0;
}
static void clear(Text *t) {
    t->length = 0;
    add(t, "", 0);
}

/* ---- tokens ---- */
static Text source, token, problem;
static const char *at;
static int64_t integer;
static double number;

const char *be_json_token(void) { return token.at; }
const char *be_json_problem(void) { return problem.at; }
int64_t be_json_integer(void) { return integer; }
double be_json_number(void) { return number; }

void be_json_start(const char *text) {
    clear(&source);
    add(&source, text, strlen(text));
    clear(&token);
    clear(&problem);
    at = source.at;
}

/* remembers the first problem, with its line and column */
int64_t be_json_fail(const char *why) {
    if (problem.length) return 0;
    int line = 1, column = 1;
    for (const char *s = source.at; s < at; s++) {
        if (*s == '\n') line++, column = 1;
        else if ((*s & 0xC0) != 0x80) column++;
    }
    char b[200];
    snprintf(b, sizeof b, "invalid JSON at line %d, column %d: %s", line, column, why);
    add(&problem, b, strlen(b));
    return 0;
}

static int hex4(const char *s, unsigned *out) {
    *out = 0;
    for (int i = 0; i < 4; i++) {
        char c = s[i];
        int d = c >= '0' && c <= '9' ? c - '0' : (c | 32) >= 'a' && (c | 32) <= 'f' ? (c | 32) - 'a' + 10 : -1;
        if (d < 0) return 0;
        *out = *out * 16 + (unsigned)d;
    }
    return 1;
}

static int64_t read_text(void) {
    clear(&token);
    at++;
    for (;;) {
        const char *run = at;
        while (*at && *at != '"' && *at != '\\' && (unsigned char)*at >= 0x20) at++;
        add(&token, run, (size_t)(at - run));
        if (*at == '"') { at++; return 's'; }
        if (!*at) return be_json_fail("the text has no end");
        if (*at != '\\') return be_json_fail("a control character must be written with \\");
        char c = at[1], plain = c == 'n' ? '\n' : c == 't' ? '\t' : c == 'r' ? '\r' : c == 'b' ? '\b' : c == 'f' ? '\f' : c == '"' || c == '\\' || c == '/' ? c : 0;
        if (plain) { add(&token, &plain, 1); at += 2; continue; }
        unsigned u, low;
        if (c != 'u' || !hex4(at + 2, &u)) return be_json_fail("invalid escape");
        if (!u) return be_json_fail("text cannot have a zero character");
        if (u >= 0xDC00 && u < 0xE000) return be_json_fail("invalid escape");
        size_t used = 6;
        if (u >= 0xD800 && u < 0xDC00) {
            if (at[6] != '\\' || at[7] != 'u' || !hex4(at + 8, &low) || low < 0xDC00 || low > 0xDFFF) return be_json_fail("invalid escape");
            u = 0x10000 + ((u - 0xD800) << 10) + (low - 0xDC00);
            used = 12;
        }
        char b[4];
        size_t n = 0;
        if (u < 0x80) b[n++] = (char)u;
        else if (u < 0x800) b[n++] = (char)(0xC0 | u >> 6);
        else if (u < 0x10000) b[n++] = (char)(0xE0 | u >> 12), b[n++] = (char)(0x80 | (u >> 6 & 63));
        else b[n++] = (char)(0xF0 | u >> 18), b[n++] = (char)(0x80 | (u >> 12 & 63)), b[n++] = (char)(0x80 | (u >> 6 & 63));
        if (u >= 0x80) b[n++] = (char)(0x80 | (u & 63));
        add(&token, b, n);
        at += used;
    }
}

static int is_digit(char c) { return c >= '0' && c <= '9'; }
static int64_t read_number(void) {
    const char *s = at;
    int whole = 1;
    if (*s == '-') s++;
    if (*s == '0') s++;
    else while (is_digit(*s)) s++;
    if (s == at || !is_digit(s[-1])) return be_json_fail("invalid number");
    if (*s == '.') {
        whole = 0;
        if (!is_digit(*++s)) return be_json_fail("invalid number");
        while (is_digit(*s)) s++;
    }
    if ((*s | 32) == 'e') {
        whole = 0;
        s++;
        if (*s == '+' || *s == '-') s++;
        if (!is_digit(*s)) return be_json_fail("invalid number");
        while (is_digit(*s)) s++;
    }
    if (is_digit(*s) || (*s | 32) == 'x') return be_json_fail("invalid number");
    errno = 0;
    if (whole) integer = strtoll(at, NULL, 10);
    int fits = whole && !errno;
    number = strtod(at, NULL);
    if (number - number != 0) return be_json_fail("the number is too large");
    at = s;
    return fits ? 'i' : 'f';
}

/* the character of the token; 's' text, 'i' int, 'f' float, 't' true, 'n' null, 'z' the end, 0 an error */
int64_t be_json_next(void) {
    while (*at == ' ' || *at == '\n' || *at == '\t' || *at == '\r') at++;
    switch (*at) {
    case 0: return 'z';
    case '{': case '}': case '[': case ']': case ',': case ':': return *at++;
    case '"': return read_text();
    case 't': if (!strncmp(at, "true", 4)) { at += 4; integer = 1; return 't'; } break;
    case 'f': if (!strncmp(at, "false", 5)) { at += 5; integer = 0; return 't'; } break;
    case 'n': if (!strncmp(at, "null", 4)) { at += 4; return 'n'; } break;
    default: if (*at == '-' || is_digit(*at)) return read_number();
    }
    return be_json_fail("unexpected character");
}

/* ---- paths: user.tags[0]["a key"] ---- */
typedef struct { int is_index; int64_t index; size_t start; } Step;
static Text names;
static Step *steps;
static size_t step_count, step_capacity;

static Step *new_step(void) {
    if (step_count == step_capacity) {
        step_capacity = step_capacity ? step_capacity * 2 : 8;
        steps = realloc(steps, step_capacity * sizeof *steps);
        if (!steps) be_die_error("out of memory");
    }
    Step *s = &steps[step_count++];
    s->is_index = 0;
    s->index = 0;
    s->start = names.length;
    return s;
}

/* how many steps, or -1 */
int64_t be_json_path(const char *p) {
    clear(&names);
    step_count = 0;
    while (*p) {
        if (*p == '[' && p[1] == '"') {
            const char *end = strstr(p + 2, "\"]");
            if (!end) return -1;
            new_step();
            add(&names, p + 2, (size_t)(end - p - 2));
            names.length++; /* keeps the zero */
            p = end + 2;
        } else if (*p == '[') {
            char *end;
            if (!is_digit(p[1]) && !(p[1] == '-' && is_digit(p[2]))) return -1;
            int64_t i = strtoll(p + 1, &end, 10);
            if (*end != ']') return -1;
            Step *s = new_step();
            s->is_index = 1;
            s->index = i;
            p = end + 1;
        } else {
            if (step_count) {
                if (*p != '.') return -1;
                p++;
            }
            size_t n = strcspn(p, ".[");
            if (!n) return -1;
            new_step();
            add(&names, p, n);
            names.length++;
            p += n;
        }
    }
    return (int64_t)step_count;
}
int64_t be_json_step_is_index(int64_t i) { return steps[i].is_index; }
int64_t be_json_step_index(int64_t i) { return steps[i].index; }
const char *be_json_step_name(int64_t i) { return names.at + steps[i].start; }

/* ---- the text that is written ---- */
static Text out;
void be_json_out_start(void) { clear(&out); }
const char *be_json_out(void) { return out.at; }
void be_json_out_raw(const char *s) { add(&out, s, strlen(s)); }
void be_json_out_line(int64_t depth) {
    add(&out, "\n", 1);
    while (depth-- > 0) add(&out, "  ", 2);
}
void be_json_out_text(const char *s) {
    add(&out, "\"", 1);
    for (;;) {
        const char *run = s;
        while ((unsigned char)*s >= 0x20 && *s != '"' && *s != '\\') s++;
        add(&out, run, (size_t)(s - run));
        if (!*s) break;
        char b[8];
        char c = *s++, name = c == '\n' ? 'n' : c == '\t' ? 't' : c == '\r' ? 'r' : c == '\b' ? 'b' : c == '\f' ? 'f' : c == '"' || c == '\\' ? c : 0;
        if (name) snprintf(b, sizeof b, "\\%c", name);
        else snprintf(b, sizeof b, "\\u%04x", (unsigned char)c);
        add(&out, b, strlen(b));
    }
    add(&out, "\"", 1);
}
void be_json_stop(const char *message) { be_die_error(message); }
