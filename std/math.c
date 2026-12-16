/* The C side of be:math (std/math.bex). Linked only into the programs that import it. */
#define _DEFAULT_SOURCE 1
#define _DARWIN_C_SOURCE 1
#define _CRT_RAND_S 1
#include <math.h>
#include <stdint.h>
#include <stdlib.h>
#if !defined(_WIN32)
#include <time.h>
#include <unistd.h>
#endif
#if defined(__APPLE__)
#include <sys/random.h>
#endif

void be_die_error(const char *message); /* runtime/be_rt.c */
void be_math_fail(const char *message) { be_die_error(message); }

#define UNARY(name) double be_math_##name(double x) { return name(x); }
#define BINARY(name) double be_math_##name(double x, double y) { return name(x, y); }
UNARY(sqrt) UNARY(cbrt) UNARY(floor) UNARY(ceil) UNARY(trunc)
/* the one of MinGW gives 1 for 0.49999999999999994 */
double be_math_round(double x) {
    double whole = trunc(x);
    return fabs(x - whole) >= 0.5 ? whole + copysign(1, x) : copysign(whole, x);
}
UNARY(sin) UNARY(cos) UNARY(tan) UNARY(asin) UNARY(acos) UNARY(atan)
UNARY(sinh) UNARY(cosh) UNARY(tanh) UNARY(asinh) UNARY(acosh) UNARY(atanh)
UNARY(exp) UNARY(exp2) UNARY(expm1) UNARY(log) UNARY(log2) UNARY(log10) UNARY(log1p)
BINARY(pow) BINARY(hypot) BINARY(atan2)

int64_t be_math_band(int64_t a, int64_t b) { return a & b; }
int64_t be_math_bor(int64_t a, int64_t b) { return a | b; }
int64_t be_math_bxor(int64_t a, int64_t b) { return a ^ b; }

static int64_t left(int64_t a, uint64_t n) { return n > 63 ? 0 : (int64_t)((uint64_t)a << n); }
static int64_t right(int64_t a, uint64_t n) {
    /* the shift of a negative number is not defined by C */
    uint64_t u = a < 0 ? ~(uint64_t)a : (uint64_t)a;
    u = n > 63 ? 0 : u >> n;
    return (int64_t)(a < 0 ? ~u : u);
}
int64_t be_math_shl(int64_t a, int64_t n) { return n < 0 ? right(a, 0 - (uint64_t)n) : left(a, (uint64_t)n); }
int64_t be_math_shr(int64_t a, int64_t n) { return n < 0 ? left(a, 0 - (uint64_t)n) : right(a, (uint64_t)n); }
int64_t be_math_ushr(int64_t a, int64_t n) {
    if (n < 0) return left(a, 0 - (uint64_t)n);
    return n > 63 ? 0 : (int64_t)((uint64_t)a >> n);
}
int64_t be_math_popcount(int64_t a) { return __builtin_popcountll((uint64_t)a); }
int64_t be_math_clz(int64_t a) { return a ? __builtin_clzll((uint64_t)a) : 64; }
int64_t be_math_ctz(int64_t a) { return a ? __builtin_ctzll((uint64_t)a) : 64; }

static uint64_t state[4];
static int seeded;

void be_math_seed(int64_t n) {
    uint64_t x = (uint64_t)n;
    for (int i = 0; i < 4; i++) { /* splitmix64 spreads the seed over the four words */
        uint64_t z = (x += 0x9E3779B97F4A7C15u);
        z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9u;
        z = (z ^ (z >> 27)) * 0x94D049BB133111EBu;
        state[i] = z ^ (z >> 31);
    }
    seeded = 1;
}

static uint64_t rotate(uint64_t x, int n) { return x << n | x >> (64 - n); }

static int64_t entropy(void) {
#if defined(_WIN32)
    unsigned a = 0, b = 0;
    rand_s(&a);
    rand_s(&b);
    return (int64_t)((uint64_t)a << 32 | b);
#else
    int64_t n;
    return getentropy(&n, sizeof n) == 0 ? n : (int64_t)time(NULL) ^ (int64_t)getpid() << 32;
#endif
}

static uint64_t next(void) {
    if (!seeded) be_math_seed(entropy());
    uint64_t out = rotate(state[1] * 5, 7) * 9, t = state[1] << 17;
    state[2] ^= state[0];
    state[3] ^= state[1];
    state[1] ^= state[2];
    state[0] ^= state[3];
    state[2] ^= t;
    state[3] = rotate(state[3], 45);
    return out;
}

double be_math_random(void) { return (double)(next() >> 11) * 0x1p-53; }

int64_t be_math_random_int(int64_t lo, int64_t hi) {
    uint64_t count = (uint64_t)hi - (uint64_t)lo + 1; /* 0: every int */
    uint64_t r = next();
    if (count) { /* the last incomplete group would favour the first numbers */
        uint64_t limit = UINT64_MAX - UINT64_MAX % count;
        while (r >= limit) r = next();
        r %= count;
    }
    return (int64_t)((uint64_t)lo + r);
}
