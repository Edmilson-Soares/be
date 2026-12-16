/* The C side of be:io (std/io.bex): files, folders, paths, the environment and processes.
 * Text goes to the module in buffers that it copies before the next call. On Windows the names
 * are UTF-8 here and UTF-16 in the system. */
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
#define WIN32_LEAN_AND_MEAN 1
#define NOMINMAX 1
#include <windows.h>
#include <shellapi.h>
#if defined(_MSC_VER)
#pragma comment(lib, "shell32")
#endif
#else
#include <dirent.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>
#if defined(__APPLE__)
#include <crt_externs.h>
#endif
extern char **environ;
#endif

void be_die_error(const char *message); /* runtime/be_rt.c */
void be_flush(void);

typedef struct { char *at; size_t length, capacity; } Text;
static Text text, problem, standard_error;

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
const char *be_io_text(void) { return text.at; }
const char *be_io_problem(void) { return problem.at; }
const char *be_io_stderr(void) { return standard_error.at; }

static int fail(const char *path, const char *why) {
    set(&problem, path);
    add(&problem, ": ", 2);
    add(&problem, why, strlen(why));
    return 0;
}

/* the lines of a file, the names in a folder or the arguments of the program */
static char **items;
static size_t item_count, item_capacity;
static void clear_items(void) {
    while (item_count) free(items[--item_count]);
}
static void add_item(const char *s, size_t n) {
    if (item_count == item_capacity) {
        item_capacity = item_capacity ? item_capacity * 2 : 16;
        items = realloc(items, item_capacity * sizeof *items);
        if (!items) be_die_error("out of memory");
    }
    char *copy = malloc(n + 1);
    if (!copy) be_die_error("out of memory");
    memcpy(copy, s, n);
    copy[n] = 0;
    items[item_count++] = copy;
}
int64_t be_io_item_count(void) { return (int64_t)item_count; }
const char *be_io_item(int64_t i) { return items[i]; }
static int by_name(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }

#if defined(_WIN32)
/* ---- Windows ---- */
static wchar_t *wide(const char *s) {
    int n = MultiByteToWideChar(CP_UTF8, 0, s, -1, NULL, 0);
    wchar_t *w = malloc((size_t)(n ? n : 1) * sizeof *w);
    if (!w) be_die_error("out of memory");
    w[0] = 0;
    MultiByteToWideChar(CP_UTF8, 0, s, -1, w, n);
    return w;
}
static void add_wide(Text *t, const wchar_t *w) {
    int n = WideCharToMultiByte(CP_UTF8, 0, w, -1, NULL, 0, NULL, NULL);
    if (n <= 0) n = 1;
    reserve(t, (size_t)n);
    t->at[t->length] = 0;
    WideCharToMultiByte(CP_UTF8, 0, w, -1, t->at + t->length, n, NULL, NULL);
    t->length += (size_t)n - 1;
}
static void slashes(Text *t) {
    for (size_t i = 0; i < t->length; i++)
        if (t->at[i] == '\\') t->at[i] = '/';
}
static int fail_last(const char *path) {
    DWORD code = GetLastError();
    wchar_t w[512];
    DWORD n = FormatMessageW(FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, NULL, code, 0, w, 512, NULL);
    while (n && (w[n - 1] == L'\n' || w[n - 1] == L'\r' || w[n - 1] == L'.')) n--;
    w[n < 512 ? n : 511] = 0;
    fail(path, "");
    add_wide(&problem, w);
    return 0;
}
static FILE *open_file(const char *path, const char *mode) {
    wchar_t *p = wide(path), *m = wide(mode);
    FILE *f = _wfopen(p, m);
    free(p);
    free(m);
    return f;
}

/* 0 nothing, 1 file, 2 folder; the size and the time stay for the next calls */
static int64_t found_size, found_modified;
int64_t be_io_kind(const char *path) {
    WIN32_FILE_ATTRIBUTE_DATA d;
    wchar_t *p = wide(path);
    BOOL ok = GetFileAttributesExW(p, GetFileExInfoStandard, &d);
    if (!ok) fail_last(path);
    free(p);
    if (!ok) return 0;
    found_size = (int64_t)((uint64_t)d.nFileSizeHigh << 32 | d.nFileSizeLow);
    found_modified = (int64_t)(((uint64_t)d.ftLastWriteTime.dwHighDateTime << 32 | d.ftLastWriteTime.dwLowDateTime) / 10000) - 11644473600000;
    return d.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY ? 2 : 1;
}

static int list_folder(const char *path) {
    Text pattern = {0};
    set(&pattern, path);
    add(&pattern, "/*", 2);
    wchar_t *p = wide(pattern.at);
    free(pattern.at);
    WIN32_FIND_DATAW d;
    HANDLE h = FindFirstFileW(p, &d);
    free(p);
    if (h == INVALID_HANDLE_VALUE) return fail_last(path);
    do {
        Text name = {0};
        add_wide(&name, d.cFileName);
        if (strcmp(name.at, ".") && strcmp(name.at, "..")) add_item(name.at, name.length);
        free(name.at);
    } while (FindNextFileW(h, &d));
    FindClose(h);
    return 1;
}
static int make_folder(const char *path) {
    wchar_t *p = wide(path);
    BOOL ok = CreateDirectoryW(p, NULL);
    if (!ok) fail_last(path);
    free(p);
    return ok || be_io_kind(path) == 2;
}
/* a link to a folder is removed without entering it */
static int is_own_folder(const char *path) {
    wchar_t *p = wide(path);
    DWORD a = GetFileAttributesW(p);
    free(p);
    return a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY && !(a & FILE_ATTRIBUTE_REPARSE_POINT);
}
int64_t be_io_remove(const char *path) {
    wchar_t *p = wide(path);
    DWORD a = GetFileAttributesW(p);
    BOOL ok = a != INVALID_FILE_ATTRIBUTES && a & FILE_ATTRIBUTE_DIRECTORY ? RemoveDirectoryW(p) : DeleteFileW(p);
    if (!ok) fail_last(path);
    free(p);
    return ok;
}
int64_t be_io_move(const char *from, const char *to) {
    wchar_t *a = wide(from), *b = wide(to);
    BOOL ok = MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED);
    if (!ok) fail_last(from);
    free(a);
    free(b);
    return ok;
}
int64_t be_io_copy(const char *from, const char *to) {
    wchar_t *a = wide(from), *b = wide(to);
    BOOL ok = CopyFileW(a, b, FALSE);
    if (!ok) fail_last(from);
    free(a);
    free(b);
    return ok;
}
void be_io_cwd(void) {
    DWORD n = GetCurrentDirectoryW(0, NULL);
    wchar_t *w = calloc(n + 1, sizeof *w);
    if (!w) be_die_error("out of memory");
    GetCurrentDirectoryW(n + 1, w);
    set(&text, "");
    add_wide(&text, w);
    free(w);
    slashes(&text);
}
int64_t be_io_chdir(const char *path) {
    wchar_t *p = wide(path);
    BOOL ok = SetCurrentDirectoryW(p);
    if (!ok) fail_last(path);
    free(p);
    return ok;
}
void be_io_temp_dir(void) {
    wchar_t w[MAX_PATH + 2];
    if (!GetTempPathW(MAX_PATH + 2, w)) w[0] = 0;
    set(&text, "");
    add_wide(&text, w);
    slashes(&text);
    if (text.length > 3 && text.at[text.length - 1] == '/') text.at[--text.length] = 0;
}
int64_t be_io_real(const char *path) {
    wchar_t *p = wide(path), w[4096];
    HANDLE h = CreateFileW(p, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    free(p);
    if (h == INVALID_HANDLE_VALUE) return fail_last(path);
    DWORD n = GetFinalPathNameByHandleW(h, w, 4096, 0);
    CloseHandle(h);
    if (!n || n >= 4096) return fail(path, "the path is too long");
    set(&text, "");
    int prefix = !wcsncmp(w, L"\\\\?\\", 4) && w[5] == L':';
    add_wide(&text, prefix ? w + 4 : w);
    slashes(&text);
    return 1;
}
int64_t be_io_env(const char *name) {
    wchar_t *k = wide(name);
    SetLastError(0);
    DWORD n = GetEnvironmentVariableW(k, NULL, 0);
    int found = n || GetLastError() != ERROR_ENVVAR_NOT_FOUND;
    wchar_t *w = calloc((size_t)n + 1, sizeof *w);
    if (!w) be_die_error("out of memory");
    if (n) GetEnvironmentVariableW(k, w, n);
    set(&text, "");
    add_wide(&text, w);
    free(w);
    free(k);
    return found;
}
void be_io_set_env(const char *name, const char *value) {
    wchar_t *k = wide(name), *v = wide(value);
    SetEnvironmentVariableW(k, v);
    free(k);
    free(v);
}
static void system_args(void) {
    int n = 0;
    LPWSTR *w = CommandLineToArgvW(GetCommandLineW(), &n);
    for (int i = 1; w && i < n; i++) {
        Text t = {0};
        add_wide(&t, w[i]);
        add_item(t.at, t.length);
        free(t.at);
    }
    LocalFree(w);
}
int64_t be_io_pid(void) { return (int64_t)GetCurrentProcessId(); }
int64_t be_io_cores(void) {
    SYSTEM_INFO i;
    GetSystemInfo(&i);
    return i.dwNumberOfProcessors;
}
#else
/* ---- Linux and macOS ---- */
static int fail_last(const char *path) { return fail(path, strerror(errno)); }
static FILE *open_file(const char *path, const char *mode) { return fopen(path, mode); }

static int64_t found_size, found_modified;
int64_t be_io_kind(const char *path) {
    struct stat s;
    if (stat(path, &s) != 0) return fail_last(path);
    found_size = s.st_size;
#if defined(__APPLE__)
    found_modified = (int64_t)s.st_mtimespec.tv_sec * 1000 + s.st_mtimespec.tv_nsec / 1000000;
#else
    found_modified = (int64_t)s.st_mtim.tv_sec * 1000 + s.st_mtim.tv_nsec / 1000000;
#endif
    return S_ISDIR(s.st_mode) ? 2 : S_ISREG(s.st_mode) ? 1 : 3;
}
static int list_folder(const char *path) {
    DIR *d = opendir(path);
    if (!d) return fail_last(path);
    for (struct dirent *e; (e = readdir(d));)
        if (strcmp(e->d_name, ".") && strcmp(e->d_name, "..")) add_item(e->d_name, strlen(e->d_name));
    closedir(d);
    return 1;
}
static int make_folder(const char *path) {
    if (mkdir(path, 0777) == 0) return 1;
    fail_last(path);
    return be_io_kind(path) == 2;
}
/* a link to a folder is removed without entering it */
static int is_own_folder(const char *path) {
    struct stat s;
    return lstat(path, &s) == 0 && S_ISDIR(s.st_mode);
}
int64_t be_io_remove(const char *path) {
    if ((is_own_folder(path) ? rmdir(path) : unlink(path)) == 0) return 1;
    return fail_last(path);
}
int64_t be_io_copy(const char *from, const char *to) {
    struct stat a, b;
    int in = open(from, O_RDONLY | O_CLOEXEC);
    if (in < 0) return fail_last(from);
    if (fstat(in, &a) != 0 || S_ISDIR(a.st_mode)) {
        close(in);
        return fail(from, "is a folder");
    }
    if (stat(to, &b) == 0 && a.st_dev == b.st_dev && a.st_ino == b.st_ino) {
        close(in);
        return fail(to, "is the same file");
    }
    int out = open(to, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, a.st_mode & 0777);
    if (out < 0) {
        fail_last(to);
        close(in);
        return 0;
    }
    static char b64k[65536];
    int ok = 1;
    for (;;) {
        ssize_t n = read(in, b64k, sizeof b64k);
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) ok = fail_last(from);
        if (n <= 0) break;
        for (ssize_t done = 0; done < n;) {
            ssize_t w = write(out, b64k + done, (size_t)(n - done));
            if (w < 0 && errno == EINTR) continue;
            if (w < 0) { ok = fail_last(to); break; }
            done += w;
        }
        if (!ok) break;
    }
    close(in);
    if (close(out) != 0 && ok) ok = fail_last(to);
    return ok;
}
int64_t be_io_move(const char *from, const char *to) {
    if (rename(from, to) == 0) return 1;
    /* another disk: only for files */
    if (errno != EXDEV || be_io_kind(from) != 1) return fail_last(from);
    return be_io_copy(from, to) && be_io_remove(from);
}
void be_io_cwd(void) {
    char *p = getcwd(NULL, 0);
    set(&text, p ? p : ".");
    free(p);
}
int64_t be_io_chdir(const char *path) { return chdir(path) == 0 ? 1 : fail_last(path); }
void be_io_temp_dir(void) {
    const char *t = getenv("TMPDIR");
    set(&text, t && *t ? t : "/tmp");
    while (text.length > 1 && text.at[text.length - 1] == '/') text.at[--text.length] = 0;
}
int64_t be_io_real(const char *path) {
    char *p = realpath(path, NULL);
    if (!p) return fail_last(path);
    set(&text, p);
    free(p);
    return 1;
}
int64_t be_io_env(const char *name) {
    const char *v = getenv(name);
    set(&text, v ? v : "");
    return v != NULL;
}
void be_io_set_env(const char *name, const char *value) { setenv(name, value, 1); }
static void system_args(void) {
#if defined(__APPLE__)
    char **v = *_NSGetArgv();
    for (int i = 1; i < *_NSGetArgc(); i++) add_item(v[i], strlen(v[i]));
#else
    FILE *f = fopen("/proc/self/cmdline", "rb");
    if (!f) return;
    Text all = {0};
    char b[4096];
    for (size_t n; (n = fread(b, 1, sizeof b, f)) > 0;) add(&all, b, n);
    fclose(f);
    int first = 1;
    for (size_t i = 0; i < all.length; i += strlen(all.at + i) + 1) {
        if (!first) add_item(all.at + i, strlen(all.at + i));
        first = 0;
    }
    free(all.at);
#endif
}
int64_t be_io_pid(void) { return getpid(); }
int64_t be_io_cores(void) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? n : 1;
}
#endif

/* ---- the same everywhere ---- */
int64_t be_io_size(void) { return found_size; }
int64_t be_io_modified(void) { return found_modified; }

int64_t be_io_read(const char *path) {
    if (be_io_kind(path) == 2) return fail(path, "is a folder");
    FILE *f = open_file(path, "rb");
    if (!f) return fail(path, strerror(errno));
    set(&text, "");
    for (;;) {
        reserve(&text, 65536);
        size_t n = fread(text.at + text.length, 1, text.capacity - text.length - 1, f);
        text.length += n;
        if (!n) break;
    }
    text.at[text.length] = 0;
    int bad = ferror(f);
    fclose(f);
    if (bad) return fail(path, "could not be read");
    if (strlen(text.at) != text.length) return fail(path, "is not text: it has a zero byte");
    return 1;
}

/* the lines of what was read, without their endings */
void be_io_split_lines(void) {
    clear_items();
    const char *s = text.at, *end = text.at + text.length;
    while (s < end) {
        const char *n = memchr(s, '\n', (size_t)(end - s)), *stop = n ? n : end;
        add_item(s, (size_t)(stop - s) - (n && stop > s && stop[-1] == '\r'));
        s = n ? n + 1 : end;
    }
}

int64_t be_io_write(const char *path, const char *data, int64_t append) {
    FILE *f = open_file(path, append ? "ab" : "wb");
    if (!f) return fail(path, strerror(errno));
    size_t n = strlen(data);
    int ok = fwrite(data, 1, n, f) == n;
    if (fclose(f) != 0) ok = 0;
    return ok ? 1 : fail(path, strerror(errno));
}

/* What was written to the file, or the names in the folder, are on the disk when it returns. */
int64_t be_io_fsync(const char *path) {
#if defined(_WIN32)
    if (be_io_kind(path) == 2) return 1; /* the system does it by itself for the names */
    wchar_t *w = wide(path);
    HANDLE f = CreateFileW(w, GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
    int64_t ok = f != INVALID_HANDLE_VALUE || fail_last(path);
    free(w);
    if (!ok) return 0;
    ok = FlushFileBuffers(f) ? 1 : fail_last(path);
    CloseHandle(f);
    return ok;
#else
    int f = open(path, O_RDONLY | O_CLOEXEC);
    if (f < 0) return fail_last(path);
#if defined(__APPLE__)
    /* there, fsync leaves the data in the memory of the disk; not every file system has the other */
    int done = fcntl(f, F_FULLFSYNC) == 0 || fsync(f) == 0;
#else
    int done = fsync(f) == 0;
#endif
    /* some file systems do not do it for folders */
    int64_t ok = done || (errno == EINVAL && be_io_kind(path) == 2) ? 1 : fail_last(path);
    close(f);
    return ok;
#endif
}

/* The file has the old text or the new one, never a part: also if the power goes. */
int64_t be_io_write_atomic(const char *path, const char *data) {
    static unsigned count;
    size_t n = strlen(path), name = n;
#if defined(_WIN32)
    while (name && path[name - 1] != '/' && path[name - 1] != '\\' && path[name - 1] != ':') name--;
#else
    while (name && path[name - 1] != '/') name--;
#endif
    if (name == n) return fail(n ? path : "''", "is not the name of a file");
    if (be_io_kind(path) == 2) return fail(path, strerror(EISDIR));
    char *temporary = malloc(n + 48), *folder = malloc(name + 2);
    if (!temporary || !folder) be_die_error("out of memory");
    /* in the same folder, or the rename would be a copy */
    snprintf(temporary, n + 48, "%.*s.%s.%lld-%u.tmp", (int)name, path, path + name, (long long)be_io_pid(), count++);
    if (name) memcpy(folder, path, name);
    strcpy(folder + name, name ? "" : ".");
    int64_t ok = be_io_write(temporary, data, 0);
#if !defined(_WIN32)
    struct stat s;
    if (ok && stat(path, &s) == 0) chmod(temporary, s.st_mode & 07777);
#endif
    ok = ok && be_io_fsync(temporary);
#if defined(_WIN32)
    if (ok) {
        wchar_t *a = wide(temporary), *b = wide(path);
        if (!MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) ok = fail_last(path);
        free(a);
        free(b);
    }
#else
    if (ok && rename(temporary, path) != 0) ok = fail_last(path);
#endif
    if (ok) {
        ok = be_io_fsync(folder);
    } else {
        /* the first problem is the one to tell */
        Text first = problem;
        problem = (Text){0};
        be_io_remove(temporary);
        free(problem.at);
        problem = first;
    }
    free(temporary);
    free(folder);
    return ok;
}

int64_t be_io_list(const char *path) {
    clear_items();
    if (!list_folder(path)) return 0;
    if (item_count) qsort(items, item_count, sizeof *items, by_name);
    return 1;
}

static int is_slash(char c) {
#if defined(_WIN32)
    if (c == '\\') return 1;
#endif
    return c == '/';
}
/* "/", "C:/" or nothing */
static size_t root_length(const char *p) {
#if defined(_WIN32)
    if (((p[0] | 32) >= 'a' && (p[0] | 32) <= 'z') && p[1] == ':') return is_slash(p[2]) ? 3 : 2;
#endif
    return is_slash(p[0]) ? 1 : 0;
}

int64_t be_io_mkdir(const char *path) {
    if (!*path) return fail("''", "is not a name");
    size_t n = strlen(path);
    char *p = malloc(n + 1);
    if (!p) be_die_error("out of memory");
    memcpy(p, path, n + 1);
    int ok = 1;
    for (size_t i = root_length(p) + 1; ok && i <= n; i++) {
        if (i < n && !is_slash(p[i])) continue;
        char c = p[i];
        p[i] = 0;
        ok = make_folder(p);
        p[i] = c;
    }
    free(p);
    return ok;
}

int64_t be_io_remove_all(const char *path) {
    if (!is_own_folder(path)) return be_io_remove(path);
    /* the list of names is shared: this level takes its own */
    clear_items();
    if (!list_folder(path)) return 0;
    char **names = items;
    size_t count = item_count;
    items = NULL;
    item_count = item_capacity = 0;
    int ok = 1;
    for (size_t i = 0; i < count; i++) {
        if (ok) {
            Text t = {0};
            set(&t, path);
            add(&t, "/", 1);
            add(&t, names[i], strlen(names[i]));
            ok = (int)be_io_remove_all(t.at);
            free(t.at);
        }
        free(names[i]);
    }
    free(names);
    return ok && be_io_remove(path);
}

/* resolves "." and ".." by name, and writes "/" */
void be_io_normalize(const char *p) {
    size_t root = root_length(p), floor;
    set(&text, "");
    for (size_t i = 0; i < root; i++) add(&text, is_slash(p[i]) ? "/" : p + i, 1);
    floor = text.length;
    int absolute = root && text.at[root - 1] == '/';
    for (p += root; *p;) {
        size_t n = 0;
        while (p[n] && !is_slash(p[n])) n++;
        size_t last = text.length; /* where the last part starts */
        while (last > floor && text.at[last - 1] != '/') last--;
        int up = n == 2 && p[0] == '.' && p[1] == '.';
        int has_parent = text.length > floor && strcmp(text.at + last, "..") != 0;
        if (!n || (n == 1 && p[0] == '.') || (up && absolute && !has_parent)) {
            /* nothing to add */
        } else if (up && has_parent) {
            text.length = last > floor ? last - 1 : last;
            text.at[text.length] = 0;
        } else {
            if (text.length > floor) add(&text, "/", 1);
            add(&text, p, n);
        }
        p += n;
        while (is_slash(*p)) p++;
    }
    if (!text.length) set(&text, ".");
}
int64_t be_io_is_absolute(const char *p) {
    size_t n = root_length(p);
    return n && is_slash(p[n - 1]);
}
/* where the last part of the path starts, and its end without slashes */
static size_t last_part(const char *p, size_t *end) {
    size_t root = root_length(p), n = strlen(p);
    while (n > root && is_slash(p[n - 1])) n--;
    *end = n;
    while (n > root && !is_slash(p[n - 1])) n--;
    return n;
}
void be_io_dirname(const char *p) {
    size_t root = root_length(p), end, start = last_part(p, &end);
    while (start > root && is_slash(p[start - 1])) start--;
    set(&text, "");
    if (start) add(&text, p, start);
    else add(&text, ".", 1);
}
void be_io_basename(const char *p) {
    size_t end, start = last_part(p, &end);
    set(&text, "");
    add(&text, p + start, end - start);
}
/* with the dot; a name like ".profile" has none */
void be_io_extname(const char *p) {
    size_t end, start = last_part(p, &end), dot = end;
    while (dot > start && p[dot - 1] != '.') dot--;
    set(&text, "");
    if (dot > start + 1 && !(dot == start + 2 && end == dot && p[start] == '.')) add(&text, p + dot - 1, end - dot + 1);
}

/* `be jit` gives the arguments after `--` (the others are its own), which it keeps until the end */
static const char *const *given_args;
static int64_t given_count = -1;
void be_io_program_args(int64_t count, const char *const *args) {
    given_count = count;
    given_args = args;
}
void be_io_args(void) {
    clear_items();
    if (given_count < 0) system_args();
    for (int64_t i = 0; i < given_count; i++) add_item(given_args[i], strlen(given_args[i]));
}

int64_t be_io_read_line(void) {
    be_flush();
    set(&text, "");
    int c;
    while ((c = getchar()) != EOF && c != '\n') {
        char b = (char)c;
        if (b) add(&text, &b, 1);
    }
    if (c == EOF && !text.length) return 0;
    if (text.length && text.at[text.length - 1] == '\r') text.at[--text.length] = 0;
    return 1;
}
void be_io_print(const char *s, int64_t to_error) {
    if (to_error) be_flush();
    fputs(s, to_error ? stderr : stdout);
    if (!to_error) be_flush();
}
void be_io_exit(int64_t code) {
    be_flush();
    exit((int)(code & 255));
}

const char *be_io_os(void) {
#if defined(_WIN32)
    return "windows";
#elif defined(__APPLE__)
    return "macos";
#else
    return "linux";
#endif
}
const char *be_io_arch(void) {
#if defined(__aarch64__) || defined(_M_ARM64)
    return "aarch64";
#else
    return "x86_64";
#endif
}

/* ---- processes: be_io_command, be_io_argument for each one, be_io_run ---- */
static char **command;
static size_t command_count, command_capacity;
static int64_t exit_code;

void be_io_argument(const char *s) {
    if (command_count + 1 >= command_capacity) {
        command_capacity = command_capacity ? command_capacity * 2 : 16;
        command = realloc(command, command_capacity * sizeof *command);
        if (!command) be_die_error("out of memory");
    }
    size_t n = strlen(s) + 1;
    char *copy = malloc(n);
    if (!copy) be_die_error("out of memory");
    memcpy(copy, s, n);
    command[command_count++] = copy;
    command[command_count] = NULL;
}
void be_io_command(const char *name) {
    while (command_count) free(command[--command_count]);
    be_io_argument(name);
}
int64_t be_io_exit_code(void) { return exit_code; }

/* what a program writes may not be text: the zero bytes are left out */
static void without_zeros(Text *t) {
    size_t n = 0;
    for (size_t i = 0; i < t->length; i++)
        if (t->at[i]) t->at[n++] = t->at[i];
    t->at[t->length = n] = 0;
}

#if defined(_WIN32)
/* the rules that the C library of Windows uses to split the command line */
static void quote(Text *line, const char *s) {
    if (line->length) add(line, " ", 1);
    if (*s && !strpbrk(s, " \t\n\v\"")) {
        add(line, s, strlen(s));
        return;
    }
    add(line, "\"", 1);
    for (;; s++) {
        size_t bars = 0;
        while (*s == '\\') s++, bars++;
        if (!*s || *s == '"') bars = bars * 2 + (*s == '"');
        while (bars--) add(line, "\\", 1);
        if (!*s) break;
        add(line, s, 1);
    }
    add(line, "\"", 1);
}
typedef struct { HANDLE pipe; Text *out; } Reader;
static DWORD WINAPI read_pipe(LPVOID p) {
    Reader *r = p;
    char b[4096];
    DWORD n;
    while (ReadFile(r->pipe, b, sizeof b, &n, NULL) && n) add(r->out, b, n);
    return 0;
}
int64_t be_io_run(void) {
    be_flush();
    size_t n = strlen(command[0]);
    if (n > 4 && (!_stricmp(command[0] + n - 4, ".bat") || !_stricmp(command[0] + n - 4, ".cmd")))
        return fail(command[0], "a batch file cannot receive arguments safely: run cmd with /c");
    Text line = {0};
    for (size_t i = 0; i < command_count; i++) quote(&line, command[i]);
    wchar_t *w = wide(line.at);
    free(line.at);
    SECURITY_ATTRIBUTES inherit = {sizeof inherit, NULL, TRUE};
    HANDLE out_read, out_write, err_read, err_write;
    if (!CreatePipe(&out_read, &out_write, &inherit, 0) || !CreatePipe(&err_read, &err_write, &inherit, 0)) return fail_last(command[0]);
    SetHandleInformation(out_read, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(err_read, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOW start = {0};
    start.cb = sizeof start;
    start.dwFlags = STARTF_USESTDHANDLES;
    start.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    start.hStdOutput = out_write;
    start.hStdError = err_write;
    PROCESS_INFORMATION child;
    BOOL ok = CreateProcessW(NULL, w, NULL, NULL, TRUE, 0, NULL, NULL, &start, &child);
    if (!ok) fail_last(command[0]);
    free(w);
    CloseHandle(out_write);
    CloseHandle(err_write);
    if (ok) {
        set(&text, "");
        set(&standard_error, "");
        Reader out = {out_read, &text}, err = {err_read, &standard_error};
        HANDLE thread = CreateThread(NULL, 0, read_pipe, &err, 0, NULL);
        if (!thread) be_die_error("could not start a thread");
        read_pipe(&out);
        WaitForSingleObject(thread, INFINITE);
        CloseHandle(thread);
        WaitForSingleObject(child.hProcess, INFINITE);
        DWORD code = 1;
        GetExitCodeProcess(child.hProcess, &code);
        exit_code = (int32_t)code;
        CloseHandle(child.hProcess);
        CloseHandle(child.hThread);
        without_zeros(&text);
        without_zeros(&standard_error);
    }
    CloseHandle(out_read);
    CloseHandle(err_read);
    return ok;
}
#else
static int open_pipe(int p[2]) {
    if (pipe(p) != 0) return 0;
    fcntl(p[0], F_SETFD, FD_CLOEXEC);
    fcntl(p[1], F_SETFD, FD_CLOEXEC);
    return 1;
}
int64_t be_io_run(void) {
    be_flush();
    int out[2] = {-1, -1}, err[2] = {-1, -1}, start[2] = {-1, -1}; /* `start`: why it could not start */
    pid_t child = -1;
    if (open_pipe(out) && open_pipe(err) && open_pipe(start)) child = fork();
    if (child < 0) {
        fail_last(command[0]);
        int all[] = {out[0], out[1], err[0], err[1], start[0], start[1]};
        for (int i = 0; i < 6; i++) if (all[i] >= 0) close(all[i]);
        return 0;
    }
    if (child == 0) {
        dup2(out[1], 1);
        dup2(err[1], 2);
        signal(SIGSEGV, SIG_DFL); /* those of the tasks */
        signal(SIGBUS, SIG_DFL);
        execvp(command[0], command);
        int why = errno;
        if (write(start[1], &why, sizeof why) < 0) _exit(126);
        _exit(127);
    }
    close(out[1]);
    close(err[1]);
    close(start[1]);
    int why = 0;
    ssize_t failed;
    while ((failed = read(start[0], &why, sizeof why)) < 0 && errno == EINTR) {}
    close(start[0]);
    set(&text, "");
    set(&standard_error, "");
    struct pollfd p[2] = {{out[0], POLLIN, 0}, {err[0], POLLIN, 0}};
    Text *into[2] = {&text, &standard_error};
    for (int open_count = 2; open_count;) {
        if (poll(p, 2, -1) < 0 && errno != EINTR) break;
        for (int i = 0; i < 2; i++) {
            if (p[i].fd < 0 || !p[i].revents) continue;
            char b[4096];
            ssize_t n = read(p[i].fd, b, sizeof b);
            if (n > 0) add(into[i], b, (size_t)n);
            else if (n == 0 || errno != EINTR) {
                p[i].fd = -1;
                open_count--;
            }
        }
    }
    close(out[0]);
    close(err[0]);
    int status = 0;
    while (waitpid(child, &status, 0) < 0 && errno == EINTR) {}
    if (failed > 0) return fail(command[0], strerror(why));
    /* as the shells do for a program that a signal ended */
    exit_code = WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
    without_zeros(&text);
    without_zeros(&standard_error);
    return 1;
}
#endif
