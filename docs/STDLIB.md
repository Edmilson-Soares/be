# Standard library

A standard module is imported by name, `import math from "be:math"` or `import { sqrt } from "be:math"`. It is inside the compiler: nothing to install, and no network.

## How a module is made

- `std/<name>.bex` is a normal BÊ module: what has `export` is the API, with the same rules for types and ownership as any program.
- `std/<name>.c` has what needs C. Its functions are `extern` in the `.bex`, with the prefix `be_<name>_`, which no other file can declare. Native executables only link the C of the modules they use; the JIT finds it inside the compiler.
- `src/frontend/stdlib.rs` lists the modules, and `src/frontend/runtime.rs` the C functions for the JIT.
- The tests are in `tests/std`, for JIT and native, with the check of leaks. Where Fogu has the same function, the expected output comes from it.

Still missing for the next modules: receiving a `String` or a `value, error` pair from C, and closing resources at the end of a scope (files, sockets).

## `be:math`

| | |
|---|---|
| `PI` `E` `TAU` `LN2` `LN10` `SQRT2` `EPSILON` `INF` `NAN` `MAX_INT` `MIN_INT` | constants |
| `abs(x)` `min(a, b)` `max(a, b)` `clamp(x, lo, hi)` | any number type, the same for all arguments; `min` and `max` ignore a NaN if the other one is a number |
| `sign(x): int` | -1, 0 or 1 |
| `floor(x)` `ceil(x)` `trunc(x)` `round(x)` | `float` to `int`; `round` takes halves away from zero |
| `roundTo(x, digits)` `fract(x)` `lerp(a, b, t)` | `digits` may be negative |
| `sqrt` `cbrt` `pow(x, y)` `hypot(x, y)` | |
| `sin` `cos` `tan` `asin` `acos` `atan` `atan2(y, x)` `sinh` `cosh` `tanh` `asinh` `acosh` `atanh` `degrees` `radians` | |
| `exp` `exp2` `expm1` `log` `log2` `log10` `log1p` | `log` is the natural logarithm |
| `isNaN` `isInf` `isFinite` | |
| `gcd(a, b)` `lcm(a, b)` `factorial(n)` `isPrime(n)` | `int` |
| `band` `bor` `bxor` `bnot` `shl` `shr` `ushr` `popcount` `clz` `ctz` | bits of an `int`; a shift of 64 or more gives 0 (`shr` keeps the sign), and a negative one goes the other way |
| `sum(&l)` `mean(&l)` `median(&l)` | `list<float>`; the list is not changed |
| `random()` `uniform(lo, hi)` `randomInt(lo, hi)` `seed(n)` | xoshiro256**, not for passwords or keys; `random` is in [0, 1), `randomInt` includes both ends |

A mistake in the arguments (`factorial(-1)`, `clamp` with `lo > hi`, `mean` of an empty list, `floor` of a NaN) and an integer result that does not fit end the program with a message. What a floating-point function cannot calculate is NaN, as in C.

### Differences from Fogu

| Fogu | BÊ |
|---|---|
| `math.sqrt(4)` | `math.sqrt(4.0)`: there are no implicit conversions |
| `round(x, digits)`, `log(x, base)` | `roundTo(x, digits)`, `log(x) / log(base)`: there are no optional arguments yet |
| `min` and `max` of any number of values or of a list | of two values |
| `sign(2.5)` is `1.0` | `1` |
| `choice(list)`, `shuffle(list)` | do not exist yet: `list[math.randomInt(0, len(list) - 1)]` |
