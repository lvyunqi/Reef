//! Record diagnostics for the semantic checker (M2 edition).
//!
//! The builders here explain record declarations and layouts (E1010 to
//! E1014) and record construction and field projection errors (E1115 to
//! E1121). Wording rules: `message` has no trailing period; `reason` and
//! `help` are complete sentences ending with a period.

use super::*;
use crate::hir::{RecordField, RecordType};

/// Joins backticked names as "`a`", "`a` and `b`" or
/// "`a`, `b` and `c`".
fn backticked(names: &[&str]) -> String {
    match names.len() {
        0 => String::new(),
        1 => format!("`{}`", names[0]),
        _ => {
            let head = names[..names.len() - 1]
                .iter()
                .map(|name| format!("`{name}`"))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{head} and `{}`", names[names.len() - 1])
        }
    }
}

/// E1010: a record declaration reuses a name already declared in this
/// program.
pub(super) fn duplicate_declaration(location: &Location, name: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1010,
        *location,
        format!("name `{name}` is declared more than once"),
        "every function, record and variant in a program must have a distinct name, because a path names its declaration by that name alone.",
        "rename one of the declarations, or remove the duplicate declaration.",
    )
}

/// E1011: a written type name does not name a declared record.
pub(super) fn unknown_type(location: &Location, name: &str, is_function: bool) -> Diagnostic {
    if is_function {
        Diagnostic::new(
            codes::E1011,
            *location,
            format!("`{name}` is a function, not a type"),
            "a function name cannot be used as a type; a type is `Int`, `Bool`, or a declared record.",
            "write a type name such as `Int`, `Bool`, or a declared record instead of the function name.",
        )
    } else {
        Diagnostic::new(
            codes::E1011,
            *location,
            format!("unknown type `{name}`"),
            "a type name must be `Int`, `Bool`, or a record declared in this program.",
            format!(
                "declare a record named `{name}` at the top level, or write `Int` or `Bool` instead."
            ),
        )
    }
}

/// E1012: a record declaration names the same field twice.
pub(super) fn duplicate_field(location: &Location, record: &str, field: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1012,
        *location,
        format!("field `{field}` is declared more than once in record `{record}`"),
        "every field of a record must have a distinct name, because a projection names its field by that name alone.",
        "rename or remove one of the two fields.",
    )
}

/// E1013: a record contains itself through its field layout.
pub(super) fn recursive_layout(location: &Location, path: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1013,
        *location,
        format!("recursive record layout: {path}"),
        "a record value stores its fields inline, so a record cannot contain itself directly or through other records.",
        "replace this field's type with a non-recursive type such as `Int`, or remove the field.",
    )
}

/// E1014: a record declares more fields than the implementation limit.
pub(super) fn too_many_fields(location: &Location, record: &str, limit: usize) -> Diagnostic {
    Diagnostic::new(
        codes::E1014,
        *location,
        format!("record `{record}` declares more than {limit} fields"),
        format!(
            "a record declaration may have at most {limit} fields, the most the compiler supports."
        ),
        format!("remove fields from `{record}`, or split its data into smaller records."),
    )
}

/// E1014: a record layout exceeds the inline value size limit.
pub(super) fn layout_too_large(
    location: &Location,
    record: &str,
    found: Option<u64>,
    limit: u32,
) -> Diagnostic {
    let found = match found {
        Some(bytes) => format!("needs {bytes} bytes"),
        None => "is too large to size".to_string(),
    };
    Diagnostic::new(
        codes::E1014,
        *location,
        format!("record `{record}` {found}, more than the {limit}-byte inline value limit"),
        format!(
            "a record value is stored inline, and one inline value may occupy at most {limit} bytes."
        ),
        format!("remove or shorten fields of `{record}` so its layout fits within {limit} bytes."),
    )
}

/// E1115: a record constructor omits one or more declared fields.
pub(super) fn missing_fields(
    location: &Location,
    record: &RecordType,
    missing: &[RecordField],
) -> Diagnostic {
    let missing_names: Vec<&str> = missing.iter().map(|field| field.name).collect();
    let declared: Vec<&str> = record.fields.iter().map(|field| field.name).collect();
    let noun = if missing.len() == 1 {
        "field"
    } else {
        "fields"
    };
    let initializers: Vec<String> = missing
        .iter()
        .map(|field| format!("{}: {}", field.name, sample_value(field.ty)))
        .collect();
    Diagnostic::new(
        codes::E1115,
        *location,
        format!(
            "missing {noun} {} in `{}`",
            backticked(&missing_names),
            record.name
        ),
        format!(
            "a constructor for `{}` must give every field in declaration order: {}.",
            record.name,
            backticked(&declared)
        ),
        format!(
            "add `{}` before the closing `)` of the constructor.",
            initializers.join(", ")
        ),
    )
}

/// E1116: a constructor writes a declared field in another position than its
/// declaration order.
pub(super) fn field_order(
    location: &Location,
    record: &RecordType,
    expected: &str,
    found: &str,
) -> Diagnostic {
    let declared: Vec<&str> = record.fields.iter().map(|field| field.name).collect();
    Diagnostic::new(
        codes::E1116,
        *location,
        format!(
            "field `{found}` is out of order in `{}`: expected `{expected}`",
            record.name
        ),
        format!(
            "the fields of `{}` must be written in declaration order: {}.",
            record.name,
            backticked(&declared)
        ),
        format!(
            "write the fields in declaration order {}; if a field value has effects, bind it to a `let` first so it still runs once.",
            backticked(&declared)
        ),
    )
}

/// E1117: a constructor or field projection names a field the record does not
/// declare.
pub(super) fn unknown_field(
    location: &Location,
    record: &RecordType,
    field: &str,
    constructor: bool,
) -> Diagnostic {
    let declared: Vec<&str> = record.fields.iter().map(|field| field.name).collect();
    let help = if constructor {
        format!(
            "give one of the fields of `{}`: {}.",
            record.name,
            backticked(&declared)
        )
    } else {
        format!(
            "read one of the fields of `{}`: {}.",
            record.name,
            backticked(&declared)
        )
    };
    Diagnostic::new(
        codes::E1117,
        *location,
        format!("record `{}` has no field `{field}`", record.name),
        format!(
            "the fields of `{}` are {}.",
            record.name,
            backticked(&declared)
        ),
        help,
    )
}

/// E1118: a constructor gives the same field twice.
pub(super) fn duplicate_initializer(
    location: &Location,
    record: &RecordType,
    field: &str,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1118,
        *location,
        format!(
            "field `{field}` is given more than once in `{}`",
            record.name
        ),
        format!(
            "each field of `{}` must be given exactly once.",
            record.name
        ),
        format!("remove the repeated `{field}` initializer so the field is given once."),
    )
}

/// E1119: a field projection is applied to a value that is not a record.
pub(super) fn field_access_non_record(
    location: &Location,
    field: &str,
    found: HType,
) -> Diagnostic {
    Diagnostic::new(
        codes::E1119,
        *location,
        format!(
            "cannot read field `{field}` from a value of type `{}`",
            found.name()
        ),
        "the `.` operator reads a field of a record value, and this value is not a record.",
        "remove the field access, or use a record value on the left of `.`.",
    )
}

/// E1120: a record constructor is given positional arguments.
pub(super) fn positional_record(location: &Location, record: &RecordType) -> Diagnostic {
    Diagnostic::new(
        codes::E1120,
        *location,
        format!(
            "record `{}` must be constructed with named fields",
            record.name
        ),
        "a record constructor gives each field by name in declaration order, never by position.",
        format!(
            "construct it with named fields, such as `{}`.",
            record.sample
        ),
    )
}

/// E1120: a function call is given named field initializers.
pub(super) fn named_function(location: &Location, name: &str, sample_call: &str) -> Diagnostic {
    Diagnostic::new(
        codes::E1120,
        *location,
        format!("function `{name}` takes positional arguments, not named fields"),
        "only a record constructor gives its arguments by field name; a function call passes values by position.",
        format!("call it with positional arguments, such as `{sample_call}`."),
    )
}

/// E1121: a record type name is used as a value or assignment target.
pub(super) fn record_as_value(location: &Location, record: &RecordType) -> Diagnostic {
    Diagnostic::new(
        codes::E1121,
        *location,
        format!("`{}` is a record type, not a value", record.name),
        "a record value is built by a constructor call that names every field.",
        format!(
            "construct a `{}` value with named fields, such as `{}`.",
            record.name, record.sample
        ),
    )
}
