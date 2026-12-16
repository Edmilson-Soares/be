//! The standard modules, `be:*`. Each one is a BÊ file in `std/`, inside the compiler; what it needs
//! from C is in a file next to it, and is only linked into the programs that use it.

pub struct Module {
    /// As in the `import`.
    pub name: &'static str,
    pub source: &'static str,
    /// Its C functions start with this; no other name with `be_` can be declared.
    pub prefix: &'static str,
    pub c: &'static str,
}

pub const MODULES: &[Module] =
    &[Module { name: "be:math", source: include_str!("../../std/math.bex"), prefix: "be_math_", c: include_str!("../../std/math.c") }];

pub fn find(name: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.name == name)
}
