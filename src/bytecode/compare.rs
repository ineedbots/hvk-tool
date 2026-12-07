//! Field-level diagnostics for differential compiler and decompiler tests.
use super::{Chunk, Prototype};

/// The first differing serialized field and its debug-formatted values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Nested field location, such as `main.children[0].code[3]`.
    pub path: String,
    /// Expected field value formatted for a diagnostic.
    pub expected: String,
    /// Actual field value formatted for a diagnostic.
    pub actual: String,
}

fn field<T: std::fmt::Debug + PartialEq>(path: String, a: &T, b: &T) -> Option<Difference> {
    (a != b).then(|| Difference {
        path,
        expected: format!("{a:?}"),
        actual: format!("{b:?}"),
    })
}

/// Return the first difference in serialized field order.
pub fn first_difference(expected: &Chunk, actual: &Chunk) -> Option<Difference> {
    if let Some(d) = field("target".into(), &expected.target, &actual.target) {
        return Some(d);
    }
    field(
        "types.length".into(),
        &expected.types.len(),
        &actual.types.len(),
    )
    .or_else(|| {
        expected
            .types
            .iter()
            .zip(&actual.types)
            .enumerate()
            .find_map(|(i, (a, b))| {
                field(format!("types[{i}].id"), &a.id, &b.id)
                    .or_else(|| field(format!("types[{i}].name"), &a.name, &b.name))
            })
    })
    .or_else(|| prototype("main", &expected.main, &actual.main))
}

fn prototype(path: &str, a: &Prototype, b: &Prototype) -> Option<Difference> {
    macro_rules! check {
        ($name:ident) => {
            if let Some(d) = field(format!("{path}.{}", stringify!($name)), &a.$name, &b.$name) {
                return Some(d);
            }
        };
    }
    check!(upvalues);
    check!(parameters);
    check!(vararg);
    check!(max_stack);
    if let Some(d) = field(format!("{path}.code.length"), &a.code.len(), &b.code.len()) {
        return Some(d);
    }
    check!(code_padding);
    for (pc, (a, b)) in a.code.iter().zip(&b.code).enumerate() {
        if a != b {
            return Some(Difference {
                path: format!("{path}.code[{pc}]"),
                expected: format!("0x{a:08x}"),
                actual: format!("0x{b:08x}"),
            });
        }
    }
    if let Some(d) = field(
        format!("{path}.constants.length"),
        &a.constants.len(),
        &b.constants.len(),
    ) {
        return Some(d);
    }
    for (i, (a, b)) in a.constants.iter().zip(&b.constants).enumerate() {
        if let Some(d) = field(format!("{path}.constants[{i}]"), a, b) {
            return Some(d);
        }
    }
    check!(hash);
    if let Some(d) = field(
        format!("{path}.children.length"),
        &a.children.len(),
        &b.children.len(),
    ) {
        return Some(d);
    }
    a.children
        .iter()
        .zip(&b.children)
        .enumerate()
        .find_map(|(i, (a, b))| prototype(&format!("{path}.children[{i}]"), a, b))
}
