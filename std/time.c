/* The C side of be:time (std/time.bex): the clocks, the zone of the system, and dates as text. */
#define _XOPEN_SOURCE 700
#define _DEFAULT_SOURCE 1
#define _DARWIN_C_SOURCE 1
#define _CRT_SECURE_NO_WARNINGS 1
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#if defined(_WIN32)
#define WIN32_LEAN_AND_MEAN 1
#include <windows.h>
#endif

void be_die_error(const char *message); /* runtime/be_rt.c */

int64_t be_time_now(void) {
#if defined(_WIN32)
    FILETIME f;
    GetSystemTimePreciseAsFileTime(&f);
    uint64_t t = (uint64_t)f.dwHighDateTime << 32 | f.dwLowDateTime; /* 100 ns since 1601 */
    return (int64_t)(t / 10000) - 11644473600000;
#else
    struct timespec t;
    clock_gettime(CLOCK_REALTIME, &t);
    return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
#endif
}

double be_time_monotonic(void) {
#if defined(_WIN32)
    LARGE_INTEGER t, frequency;
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart / (double)frequency.QuadPart;
#else
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + (double)t.tv_nsec / 1e9;
#endif
}

static int64_t floor_div(int64_t a, int64_t b) { return a / b - (a % b < 0); }
static int64_t floor_mod(int64_t a, int64_t b) { return a - floor_div(a, b) * b; }

/* days since 1970-01-01 in the Gregorian calendar (Howard Hinnant's algorithm) */
static int64_t days_of(int64_t y, int64_t m, int64_t d) {
    y -= m <= 2;
    int64_t era = floor_div(y, 400), of_era = y - era * 400;
    int64_t of_year = (153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1;
    return era * 146097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719468;
}

typedef struct { int64_t year, month, day, hour, minute, second, millis, weekday, day_of_year; } Parts;

static Parts parts_of(int64_t ms, int64_t offset) {
    Parts p;
    int64_t seconds = floor_div(ms, 1000) + offset * 60, days = floor_div(seconds, 86400), rest = floor_mod(seconds, 86400);
    p.millis = floor_mod(ms, 1000);
    p.hour = rest / 3600;
    p.minute = rest / 60 % 60;
    p.second = rest % 60;
    p.weekday = floor_mod(days + 4, 7);
    int64_t z = days + 719468, era = floor_div(z, 146097), of_era = z - era * 146097;
    int64_t y = (of_era - of_era / 1460 + of_era / 36524 - of_era / 146096) / 365;
    int64_t of_year = of_era - (365 * y + y / 4 - y / 100), m = (5 * of_year + 2) / 153;
    p.day = of_year - (153 * m + 2) / 5 + 1;
    p.month = m < 10 ? m + 3 : m - 9;
    p.year = y + era * 400 + (p.month <= 2);
    p.day_of_year = days - days_of(p.year, 1, 1) + 1;
    return p;
}

/* 0 year, 1 month, 2 day, 3 hour, 4 minute, 5 second, 6 millis, 7 weekday, 8 day of the year */
int64_t be_time_part(int64_t ms, int64_t offset, int64_t which) {
    Parts p = parts_of(ms, offset);
    int64_t all[] = {p.year, p.month, p.day, p.hour, p.minute, p.second, p.millis, p.weekday, p.day_of_year};
    return all[which];
}

int64_t be_time_days(int64_t y, int64_t m, int64_t d) { return days_of(y, m, d); }

/* minutes east of UTC in the zone of the system, at that instant */
int64_t be_time_local_offset(int64_t ms) {
    time_t t = (time_t)floor_div(ms, 1000);
    struct tm l;
#if defined(_WIN32)
    if (localtime_s(&l, &t) != 0) return 0;
#else
    tzset();
    if (!localtime_r(&t, &l)) return 0;
#endif
    int64_t there = days_of(l.tm_year + 1900, l.tm_mon + 1, l.tm_mday) * 86400 + l.tm_hour * 3600 + l.tm_min * 60 + l.tm_sec;
    return (there - (int64_t)t) / 60;
}

static const char *const months[] = {"January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"};
static const char *const weekdays[] = {"Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"};

/* ISO 8601: the week belongs to the year of its Thursday */
static int64_t iso_week(const Parts *p, int64_t *year) {
    int64_t days = days_of(p->year, p->month, p->day), thursday = days - floor_mod(p->weekday + 6, 7) + 3;
    Parts t = parts_of(thursday * 86400000, 0);
    *year = t.year;
    return (t.day_of_year - 1) / 7 + 1;
}
int64_t be_time_week(int64_t ms, int64_t offset) {
    Parts p = parts_of(ms, offset);
    int64_t year;
    return iso_week(&p, &year);
}

/* the text that the module copies before the next call */
static char *text;
static size_t length, capacity;
static void add(const char *s, size_t n) {
    if (length + n + 1 > capacity) {
        capacity = (length + n + 1) * 2;
        text = realloc(text, capacity);
        if (!text) be_die_error("out of memory");
    }
    memcpy(text + length, s, n);
    text[length += n] = 0;
}
static void add_text(const char *s) { add(s, strlen(s)); }
static void add_number(int64_t v, int width) {
    char b[32];
    snprintf(b, sizeof b, "%0*lld", width + (v < 0), (long long)v);
    add_text(b);
}
static void add_offset(int64_t offset, int colon) {
    int64_t o = offset < 0 ? -offset : offset;
    add(offset < 0 ? "-" : "+", 1);
    add_number(o / 60, 2);
    if (colon) add(":", 1);
    add_number(o % 60, 2);
}

static void format(int64_t ms, int64_t offset, const char *f) {
    Parts p = parts_of(ms, offset);
    int64_t hour12 = p.hour % 12 ? p.hour % 12 : 12, year;
    for (; *f; f++) {
        if (*f != '%' || !f[1]) { add(f, 1); continue; }
        switch (*++f) {
        case 'Y': add_number(p.year, 4); break;
        case 'y': add_number(floor_mod(p.year, 100), 2); break;
        case 'm': add_number(p.month, 2); break;
        case 'd': add_number(p.day, 2); break;
        case 'e': if (p.day < 10) add(" ", 1); add_number(p.day, 1); break;
        case 'H': add_number(p.hour, 2); break;
        case 'I': add_number(hour12, 2); break;
        case 'M': add_number(p.minute, 2); break;
        case 'S': add_number(p.second, 2); break;
        case '3': if (f[1] == 'f') { f++; add_number(p.millis, 3); } else add_text("%3"); break;
        case 'p': add_text(p.hour < 12 ? "AM" : "PM"); break;
        case 'A': add_text(weekdays[p.weekday]); break;
        case 'a': add(weekdays[p.weekday], 3); break;
        case 'B': add_text(months[p.month - 1]); break;
        case 'b': add(months[p.month - 1], 3); break;
        case 'j': add_number(p.day_of_year, 3); break;
        case 'V': add_number(iso_week(&p, &year), 2); break;
        case 'G': iso_week(&p, &year); add_number(year, 4); break;
        case 'u': add_number(p.weekday ? p.weekday : 7, 1); break;
        case 'w': add_number(p.weekday, 1); break;
        case 'z': add_offset(offset, 0); break;
        case ':': if (f[1] == 'z') { f++; add_offset(offset, 1); } else add_text("%:"); break;
        case 'Z': if (offset) add_offset(offset, 1); else add_text("UTC"); break;
        case 's': add_number(floor_div(ms, 1000), 1); break;
        case 'F': format(ms, offset, "%Y-%m-%d"); break;
        case 'T': format(ms, offset, "%H:%M:%S"); break;
        case '%': add("%", 1); break;
        default: add(f - 1, 2); /* not a code: it stays */
        }
    }
}

const char *be_time_format(int64_t ms, int64_t offset, const char *f) {
    length = 0;
    add("", 0);
    format(ms, offset, f);
    return text;
}

static int64_t parsed_ms, parsed_offset;
int64_t be_time_parsed_ms(void) { return parsed_ms; }
int64_t be_time_parsed_offset(void) { return parsed_offset; }

/* exactly or at most `n` digits */
static int digits(const char **s, int n, int exact, int64_t *out) {
    int64_t v = 0;
    int i = 0;
    for (; i < n && **s >= '0' && **s <= '9'; i++) v = v * 10 + *(*s)++ - '0';
    *out = v;
    return exact ? i == n : i > 0;
}
static int same(char a, char b) { return (a | 32) == (b | 32); }
static int starts(const char *s, const char *word, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (!s[i] || !same(s[i], word[i])) return 0;
    return 1;
}
static int name(const char **s, const char *const *names, int count, int whole, int64_t *out) {
    for (int i = 0; i < count; i++) {
        size_t n = whole ? strlen(names[i]) : 3;
        if (starts(*s, names[i], n)) { *s += n; *out = i; return 1; }
    }
    return 0;
}
/* Z, UTC, GMT, +01, +0100 or +01:00 */
static int zone(const char **s, int64_t *offset) {
    *offset = 0;
    if (starts(*s, "utc", 3) || starts(*s, "gmt", 3)) { *s += 3; return 1; }
    if (same(**s, 'z')) { (*s)++; return 1; }
    if (**s != '+' && **s != '-') return 0;
    int sign = *(*s)++ == '-' ? -1 : 1;
    int64_t h, m = 0;
    if (!digits(s, 2, 1, &h)) return 0;
    if (**s == ':') { (*s)++; if (!digits(s, 2, 1, &m)) return 0; }
    else if (**s >= '0' && **s <= '9' && !digits(s, 2, 1, &m)) return 0;
    *offset = sign * (h * 60 + m);
    return h < 24 && m < 60;
}

typedef struct { int64_t year, month, day, hour, minute, second, millis, offset, seconds, pm; int has_offset, has_seconds; } Fields;

static int scan(const char **s, const char *f, Fields *r) {
    int64_t ignored;
    for (; *f; f++) {
        if (*f != '%') {
            if (*(*s)++ != *f) return 0;
            continue;
        }
        int ok = 1;
        switch (*++f) {
        case 'Y': ok = digits(s, 4, 1, &r->year); break;
        case 'y': ok = digits(s, 2, 1, &r->year); r->year += r->year < 69 ? 2000 : 1900; break;
        case 'm': ok = digits(s, 2, 0, &r->month); break;
        case 'e': while (**s == ' ') (*s)++; /* and then as %d */
        /* fall through */
        case 'd': ok = digits(s, 2, 0, &r->day); break;
        case 'H': case 'I': ok = digits(s, 2, 0, &r->hour); if (*f == 'I') ok = ok && r->hour >= 1 && r->hour <= 12; break;
        case 'M': ok = digits(s, 2, 0, &r->minute); break;
        case 'S': ok = digits(s, 2, 0, &r->second); break;
        case '3': ok = *++f == 'f' && digits(s, 3, 1, &r->millis); break;
        case 'p': r->pm = same(**s, 'p'); ok = starts(*s, r->pm ? "pm" : "am", 2); if (ok) *s += 2; r->pm++; break;
        case 'B': ok = name(s, months, 12, 1, &r->month); r->month++; break;
        case 'b': ok = name(s, months, 12, 0, &r->month); r->month++; break;
        case 'A': ok = name(s, weekdays, 7, 1, &ignored); break;
        case 'a': ok = name(s, weekdays, 7, 0, &ignored); break;
        case ':': if (*++f != 'z') return 0;
        /* fall through */
        case 'z': case 'Z': ok = zone(s, &r->offset); r->has_offset = 1; break;
        case 's': ok = digits(s, 15, 0, &r->seconds); r->has_seconds = 1; break;
        case 'F': ok = scan(s, "%Y-%m-%d", r); break;
        case 'T': ok = scan(s, "%H:%M:%S", r); break;
        case '%': ok = *(*s)++ == '%'; break;
        default: return 0;
        }
        if (!ok) return 0;
    }
    return 1;
}

static int64_t finish(const Fields *r) {
    static const int lengths[] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (r->has_seconds) {
        parsed_ms = r->seconds * 1000 + r->millis;
        parsed_offset = r->has_offset ? r->offset : 0;
        return 1;
    }
    int64_t y = r->year, hour = r->pm ? r->hour % 12 + (r->pm == 2 ? 12 : 0) : r->hour;
    if (r->month < 1 || r->month > 12 || hour > 23 || r->minute > 59 || r->second > 59) return 0;
    int leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    if (r->day < 1 || r->day > lengths[r->month - 1] + (r->month == 2 && leap)) return 0;
    parsed_offset = r->has_offset ? r->offset : 0;
    parsed_ms = ((days_of(y, r->month, r->day) * 24 + hour) * 60 + r->minute - parsed_offset) * 60000 + r->second * 1000 + r->millis;
    return 1;
}

int64_t be_time_parse_format(const char *s, const char *f) {
    Fields r = {1970, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0};
    return scan(&s, f, &r) && !*s && finish(&r);
}

/* 2026-11-04, with an optional time, fraction of the second and zone */
int64_t be_time_parse(const char *s) {
    Fields r = {1970, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0};
    if (!scan(&s, "%Y-", &r) || !digits(&s, 2, 1, &r.month) || *s++ != '-' || !digits(&s, 2, 1, &r.day)) return 0;
    if (!*s) return finish(&r);
    if (!same(*s, 't') && *s != ' ') return 0;
    s++;
    if (!digits(&s, 2, 1, &r.hour) || *s++ != ':' || !digits(&s, 2, 1, &r.minute)) return 0;
    if (*s == ':') {
        s++;
        if (!digits(&s, 2, 1, &r.second)) return 0;
        if (*s == '.' || *s == ',') {
            s++;
            int i = 0;
            for (; *s >= '0' && *s <= '9'; i++, s++)
                if (i < 3) r.millis = r.millis * 10 + *s - '0';
            if (!i) return 0;
            for (; i < 3; i++) r.millis *= 10;
        }
    }
    if (*s) {
        r.has_offset = 1;
        if (!zone(&s, &r.offset)) return 0;
    }
    return !*s && finish(&r);
}
