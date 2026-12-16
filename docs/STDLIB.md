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

## `be:test` and `be test`

```
// tests/math.test.bex
import { equal, notNil } from "be:test"
import { divide } from "../src/lib"

fn test_divide() {
    equal(divide(10, 2)?, 5)          // an error that reaches the test fails it
}

fn test_divide_by_zero() {
    const _, err = divide(1, 0)
    notNil(err)
    equal(err.message, "division by zero")
}
```

`be test [path]... [-t text] [--timeout 30s]` looks for the files `*.test.bex` of the project (or of the paths) and runs their functions `test_*`, which have no parameters and return nothing. `-t` chooses the tests with that text in the name. Folders that are hidden or called `build` or `node_modules`, and other projects inside this one, are skipped.

- Each test is a program of its own, in another process: the top-level variables start again, and a test that fails, crashes or does not end (30 s) does not stop the others. They run at the same time, so two tests must not write the same file.
- What a test prints is only shown if it fails.
- The exit code is 0 if everything passed, 1 if something failed or does not compile, 2 if there was nothing to run.
- A test file has no `main`. It imports the exports of other files; a file with `main` cannot be imported, so what is to be tested goes in a module.

| | |
|---|---|
| `equal(actual, expected)` `notEqual(actual, unwanted)` | numbers, text, `bool`, `char` |
| `near(actual, expected, tolerance)` | `float` |
| `equalLists(actual, expected)` | element by element |
| `isTrue(x)` `isFalse(x)` | |
| `isNil(x)` `notNil(x)` | errors and optionals |
| `fail(message)` | |

The first expectation that fails ends the test, with the file and line of the call. The compiler adds that place as a last argument: the functions of `std/test.bex` have one parameter more, `at`.

### Differences from Fogu

`test("name", fn)` and `expect(x).toBe(y)` need functions as values and interfaces, which BÊ does not have yet.
