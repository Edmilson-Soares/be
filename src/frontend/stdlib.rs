//! The standard modules, `be:*`. Each one is a BÊ file in `std/`, inside the compiler; what it needs
//! from the system is in `crates/be-std`, or in a C file next to it.

pub struct Module {
    /// As in the `import`.
    pub name: &'static str,
    pub source: &'static str,
    /// Its native functions start with this; no other name with `be_` can be declared.
    pub prefix: &'static str,
    /// None: in `crates/be-std`.
    pub c: Option<&'static str>,
}

pub const MODULES: &[Module] = &[
    Module { name: "be:math", source: include_str!("../../std/math.bex"), prefix: "be_math_", c: None },
    Module { name: "be:io", source: include_str!("../../std/io.bex"), prefix: "be_io_", c: Some(include_str!("../../std/io.c")) },
    Module { name: "be:json", source: include_str!("../../std/json.bex"), prefix: "be_json_", c: Some(include_str!("../../std/json.c")) },
    Module { name: "be:net", source: include_str!("../../std/net.bex"), prefix: "be_net_", c: Some(include_str!("../../std/net.c")) },
    Module { name: "be:time", source: include_str!("../../std/time.bex"), prefix: "be_time_", c: Some(include_str!("../../std/time.c")) },
    Module { name: TEST, source: include_str!("../../std/test.bex"), prefix: "be_test_", c: Some(include_str!("../../std/test.c")) },
];

/// The last parameter of its functions is the place of the call, which `modules` adds.
pub const TEST: &str = "be:test";

pub fn find(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}
