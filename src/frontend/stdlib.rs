//! The standard modules, `be:*`. Each one is a BÊ file in `std/`, inside the compiler; what it needs
//! from the system is in `crates/be-std`, and is only linked into the programs that use it.

pub struct Module {
    /// As in the `import`.
    pub name: &'static str,
    pub source: &'static str,
    /// The native functions start with one of these; no other name with `be_` can be declared.
    pub prefix: &'static str,
}

pub const MODULES: &[Module] = &[
    Module { name: "be:math", source: include_str!("../../std/math.bex"), prefix: "be_math_" },
    Module { name: "be:io", source: include_str!("../../std/io.bex"), prefix: "be_io_" },
    Module { name: "be:fs", source: include_str!("../../std/fs.bex"), prefix: "be_io_" },
    Module { name: "be:path", source: include_str!("../../std/path.bex"), prefix: "be_io_" },
    Module { name: "be:process", source: include_str!("../../std/process.bex"), prefix: "be_io_" },
    Module { name: "be:process/io", source: include_str!("../../std/process/io.bex"), prefix: "be_io_" },
    Module { name: "be:process/stdin", source: include_str!("../../std/process/stdin.bex"), prefix: "be_io_" },
    Module { name: "be:process/stdout", source: include_str!("../../std/process/stdout.bex"), prefix: "be_io_" },
    Module { name: "be:process/stderr", source: include_str!("../../std/process/stderr.bex"), prefix: "be_io_" },
    Module { name: "be:system", source: include_str!("../../std/system.bex"), prefix: "be_io_" },
    Module { name: "be:json", source: include_str!("../../std/json.bex"), prefix: "be_json_" },
    Module { name: "be:http", source: include_str!("../../std/http.bex"), prefix: "be_http_" },
    Module { name: "be:net", source: include_str!("../../std/net.bex"), prefix: "be_net_" },
    Module { name: "be:net/tcp", source: include_str!("../../std/net/tcp.bex"), prefix: "be_net_" },
    Module { name: "be:net/udp", source: include_str!("../../std/net/udp.bex"), prefix: "be_net_" },
    Module { name: "be:signal", source: include_str!("../../std/signal.bex"), prefix: "be_signal_" },
    Module { name: "be:std", source: include_str!("../../std/std.bex"), prefix: "be_std_" },
    Module { name: "be:time", source: include_str!("../../std/time.bex"), prefix: "be_time_" },
    Module { name: PRELUDE, source: include_str!("../../std/prelude.bex"), prefix: "be_text_" },
    Module { name: TEST, source: include_str!("../../std/test.bex"), prefix: "be_test_" },
];

/// The methods of text and lists that are written in BÊ: the checker looks there for `text_upper`.
pub const PRELUDE: &str = "be:prelude";

/// Their names: only the programs with one of them load the module.
pub const METHODS: &[&str] = &[
    "upper", "lower", "trim", "trim_start", "trim_end", "split", "lines", "chars", "contains", "starts_with", "ends_with",
    "index_of", "last_index_of", "replace", "repeat", "slice", "pad_start", "pad_end", "join", "first", "last",
    "map", "filter", "find", "find_index", "any", "all", "each", "reduce", "sort", "reverse", "concat",
    "text", "hex", "base64", "to_list", "append", "fill", "clear",
    "read_u8", "read_i8", "read_u16", "read_i16", "read_u32", "read_i32", "read_i64", "read_f32", "read_f64",
    "write_u8", "write_i8", "write_u16", "write_i16", "write_u32", "write_i32", "write_i64", "write_f32", "write_f64",
];

/// The last parameter of its functions is the place of the call, which `modules` adds.
pub const TEST: &str = "be:test";

pub fn find(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}
