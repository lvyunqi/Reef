//! Record declarations, type resolution and layout (M2 edition).
//!
//! The checker resolves every top-level `record` declaration before any
//! function body is checked: names are unique, fields are unique, field
//! types resolve to `Int`, `Bool` or a declared record, and the layout is
//! finite and within the implementation limits. Each declared record becomes
//! one shared [`RecordType`] value carrying its fields, offsets, size and a
//! sample constructor.

use super::*;
use crate::hir::{RecordField, RecordType};
use crate::intern;

/// The largest number of fields one record declaration may have.
pub const MAX_RECORD_FIELDS: usize = 1024;

/// The largest size in bytes of one inline record value.
pub const MAX_INLINE_BYTES: u32 = 65536;

/// The alignment in bytes of every value type the current compiler supports:
/// `Int`, `Bool` and records of them all occupy whole 8-byte words.
const RECORD_ALIGN: u32 = 8;

/// The size in bytes of one scalar value.
const SCALAR_SIZE: u64 = 8;

/// The resolved record types of one program, keyed by declared name.
pub(super) struct RecordTable {
    records: HashMap<String, &'static RecordType>,
}

impl RecordTable {
    /// The resolved record type declared as `name`, if any.
    pub(super) fn get(&self, name: &str) -> Option<&'static RecordType> {
        self.records.get(name).copied()
    }
}

/// Resolves every record declaration of `program` and checks its name,
/// fields and layout. `functions` maps every declared function name to its
/// index, for the shared declaration namespace and the "not a type" message.
pub(super) fn build_records(
    program: &ast::Program,
    functions: &HashMap<String, usize>,
) -> Result<RecordTable, Diagnostic> {
    let mut declarations: HashMap<&str, &ast::Record> = HashMap::new();
    for record in &program.records {
        if let Some(&earlier) = declarations.get(record.name.as_str()) {
            let location = if is_later(&record.name_loc, &earlier.name_loc) {
                &record.name_loc
            } else {
                &earlier.name_loc
            };
            return Err(duplicate_declaration(location, &record.name));
        }
        if let Some(&index) = functions.get(&record.name) {
            let function = &program.functions[index];
            let location = if is_later(&record.name_loc, &function.name_loc) {
                &record.name_loc
            } else {
                &function.name_loc
            };
            return Err(duplicate_declaration(location, &record.name));
        }
        declarations.insert(record.name.as_str(), record);
    }
    let mut builder = LayoutBuilder {
        declarations,
        functions,
        built: HashMap::new(),
        stack: Vec::new(),
    };
    for record in &program.records {
        builder.visit(record)?;
    }
    Ok(RecordTable {
        records: builder.built,
    })
}

/// Whether `left` is written after `right` in the source.
fn is_later(left: &Location, right: &Location) -> bool {
    (left.line, left.column) > (right.line, right.column)
}

/// Depth-first layout computation over the declared records.
struct LayoutBuilder<'a> {
    declarations: HashMap<&'a str, &'a ast::Record>,
    functions: &'a HashMap<String, usize>,
    built: HashMap<String, &'static RecordType>,
    stack: Vec<&'a str>,
}

impl<'a> LayoutBuilder<'a> {
    /// Computes and returns the layout of `record`, visiting the records its
    /// fields name first. A field type that names a record already on the
    /// stack closes a layout cycle.
    fn visit(&mut self, record: &'a ast::Record) -> Result<&'static RecordType, Diagnostic> {
        if let Some(built) = self.built.get(&record.name) {
            return Ok(*built);
        }
        self.stack.push(record.name.as_str());
        let result = self.layout(record);
        self.stack.pop();
        result
    }

    /// Builds one record's fields, offsets, size and sample while the record
    /// is on the visiting stack.
    fn layout(&mut self, record: &'a ast::Record) -> Result<&'static RecordType, Diagnostic> {
        let mut seen = HashSet::new();
        let mut fields = Vec::with_capacity(record.fields.len());
        let mut offset: u64 = 0;
        for field in &record.fields {
            if !seen.insert(field.name.as_str()) {
                return Err(duplicate_field(&field.name_loc, &record.name, &field.name));
            }
            if fields.len() >= MAX_RECORD_FIELDS {
                return Err(too_many_fields(
                    &field.name_loc,
                    &record.name,
                    MAX_RECORD_FIELDS,
                ));
            }
            let ty = self.resolve_field_type(field)?;
            let size = match ty {
                HType::Record(inner) => u64::from(inner.size),
                _ => SCALAR_SIZE,
            };
            let field_offset = offset;
            let next = offset.checked_add(size).ok_or_else(|| {
                layout_too_large(&record.name_loc, &record.name, None, MAX_INLINE_BYTES)
            })?;
            if next > u64::from(MAX_INLINE_BYTES) {
                return Err(layout_too_large(
                    &record.name_loc,
                    &record.name,
                    Some(next),
                    MAX_INLINE_BYTES,
                ));
            }
            offset = next;
            fields.push(RecordField {
                name: intern::intern(&field.name),
                ty,
                offset: field_offset as u32,
            });
        }
        let size = offset as u32;
        let sample = self.sample(&record.name, &fields);
        let leaked: &'static RecordType = Box::leak(Box::new(RecordType {
            name: intern::intern(&record.name),
            fields: Box::leak(fields.into_boxed_slice()),
            size,
            align: RECORD_ALIGN,
            sample: intern::intern(&sample),
        }));
        self.built.insert(record.name.clone(), leaked);
        Ok(leaked)
    }

    /// Resolves one field's written type, reporting an unknown name, a
    /// function name, or a field type that closes a layout cycle.
    fn resolve_field_type(&mut self, field: &ast::RecordField) -> Result<HType, Diagnostic> {
        match field.ty {
            Type::Int => Ok(HType::Int),
            Type::Bool => Ok(HType::Bool),
            Type::Record(name, location) => {
                if let Some(position) = self.stack.iter().position(|entry| *entry == name) {
                    let mut parts: Vec<String> = self.stack[position..]
                        .iter()
                        .map(|entry| format!("`{entry}`"))
                        .collect();
                    parts.push(format!("`{name}`"));
                    return Err(recursive_layout(&location, &parts.join(" -> ")));
                }
                if let Some(declaration) = self.declarations.get(name).copied() {
                    return self.visit(declaration).map(HType::Record);
                }
                Err(unknown_type(
                    &location,
                    name,
                    self.functions.contains_key(name),
                ))
            }
        }
    }

    /// Builds the sample constructor of a record from its resolved fields.
    fn sample(&self, name: &str, fields: &[RecordField]) -> String {
        let parts: Vec<String> = fields
            .iter()
            .map(|field| format!("{}: {}", field.name, sample_value(field.ty)))
            .collect();
        format!("{name}({})", parts.join(", "))
    }
}
