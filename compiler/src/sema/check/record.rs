//! Aggregate declarations, type resolution and layout (M2 edition).
//!
//! The checker resolves every top-level `record` and `variant` declaration
//! together with the built-in `Option<T>` instantiations before any function
//! body is checked: names are unique across functions, records and variants,
//! fields and cases are unique, member types resolve to `Int`, `Bool`, a
//! record, a variant or `Option<T>`, and layouts are finite and within the
//! inline limits. Each declared type becomes one shared `RecordType` or
//! `VariantType` value carrying its members, layout and a sample value.

use super::*;
use crate::hir::{RecordField, RecordType, VariantCase, VariantType};
use crate::intern;

/// The largest number of fields one record declaration may have.
pub const MAX_RECORD_FIELDS: usize = 1024;

/// The largest number of cases one variant declaration may have.
pub const MAX_VARIANT_CASES: usize = 1024;

/// The largest size in bytes of one inline value (record, variant or Option).
pub const MAX_INLINE_BYTES: u32 = 65536;

/// Alignment in bytes of every aggregate value in the M2 edition: tags are
/// 8-byte words and every member is 8-byte aligned.
const VALUE_ALIGN: u32 = 8;

/// Size in bytes of a tag and of an `Int` or `Bool` value.
const WORD_SIZE: u64 = 8;

/// The resolved types of one program: records and variants by declared
/// name, and `Option<T>` instantiations by their inner `HType`. Stored under
/// the historical name `RecordTable` so callers share one lookup handle.
pub(super) struct RecordTable {
    records: HashMap<String, &'static RecordType>,
    variants: HashMap<String, &'static VariantType>,
    options: std::cell::RefCell<HashMap<HType, &'static VariantType>>,
}

impl RecordTable {
    /// The resolved record type declared as `name`, if any.
    pub(super) fn get(&self, name: &str) -> Option<&'static RecordType> {
        self.records.get(name).copied()
    }

    /// The resolved user variant type declared as `name`, if any.
    pub(super) fn variant(&self, name: &str) -> Option<&'static VariantType> {
        self.variants.get(name).copied()
    }

    /// The `Option<T>` instantiation for `inner`, building and caching
    /// its layout on demand (all named aggregates are already built and
    /// acyclic by the time bodies are checked).
    pub(super) fn option(&self, inner: HType) -> &'static VariantType {
        if let Some(&existing) = self.options.borrow().get(&inner) {
            return existing;
        }
        let size = option_total_size(inner).unwrap_or(MAX_INLINE_BYTES);
        let variant = make_option_type(inner, size);
        self.options.borrow_mut().insert(inner, variant);
        variant
    }

    /// Builds (interned) the layout of `Result<ok, err>` or reports `E1014`
    /// when the inline value exceeds `MAX_INLINE_BYTES`. Interning makes the
    /// returned reference canonical for a given `(ok, err)` pair.
    pub(super) fn result_checked(
        &self,
        ok: HType,
        err: HType,
        location: Location,
    ) -> Result<&'static VariantType, Diagnostic> {
        let size = result_total_size(ok, err).ok_or_else(|| {
            let payload = inline_size(ok).max(inline_size(err));
            let aligned = align_to_word(payload).unwrap_or(u64::from(MAX_INLINE_BYTES));
            let total = WORD_SIZE.saturating_add(aligned);
            layout_too_large(
                &location,
                &format!("Result<{}, {}>", ok.name(), err.name()),
                Some(total),
                MAX_INLINE_BYTES,
            )
        })?;
        Ok(make_result_type(ok, err, size))
    }

    /// Checked `Option<T>` instantiation for real constructors: rejects a
    /// layout over `MAX_INLINE_BYTES` with E1014 at `location` and caches
    /// the verified layout for later `ast_type` and codegen lookups.
    pub(super) fn option_checked(
        &self,
        inner: HType,
        location: Location,
    ) -> Result<&'static VariantType, Diagnostic> {
        let size = option_total_size(inner).ok_or_else(|| {
            let total = WORD_SIZE.saturating_add(inline_size(inner));
            layout_too_large(
                &location,
                &format!("Option<{}>", inner.name()),
                Some(total),
                MAX_INLINE_BYTES,
            )
        })?;
        if let Some(&existing) = self.options.borrow().get(&inner) {
            return Ok(existing);
        }
        let variant = make_option_type(inner, size);
        self.options.borrow_mut().insert(inner, variant);
        Ok(variant)
    }
}

/// Entry of the DFS stack for cycle diagnostics: the type's name, whether
/// it is a plain record, and whether the edge entering it crossed `Option`
/// (pure record cycles that never cross `Option` use E1013, others E1020).
struct StackEntry {
    label: String,
    pure_record: bool,
    via_option: bool,
}

/// Resolves all record and variant declarations of `program`, including
/// built-in `Option<T>` layouts. `functions` maps every declared function
/// name to its index, for the shared namespace and "not a type" message.
pub(super) fn build_records(
    program: &ast::Program,
    functions: &HashMap<String, usize>,
    edition: Edition,
) -> Result<RecordTable, Diagnostic> {
    let mut record_decls: HashMap<&str, &ast::Record> = HashMap::new();
    let mut variant_decls: HashMap<&str, &ast::Variant> = HashMap::new();
    let mut names: Vec<(&str, Location)> = Vec::new();
    for record in &program.records {
        record_decls.insert(record.name.as_str(), record);
        names.push((record.name.as_str(), record.name_loc));
    }
    for variant in &program.variants {
        variant_decls.insert(variant.name.as_str(), variant);
        names.push((variant.name.as_str(), variant.name_loc));
    }
    for function in &program.functions {
        names.push((function.name.as_str(), function.name_loc));
    }
    names.sort_by_key(|(_, loc)| (loc.line, loc.column));
    let mut seen_names: HashSet<&str> = HashSet::new();
    for (name, loc) in &names {
        if !seen_names.insert(name) {
            return Err(duplicate_declaration(loc, name));
        }
    }
    // `Option` is a reserved built-in type constructor name only under the
    // M2 edition, and only for record/variant type declarations: in M1
    // `Option` is an ordinary identifier (so `fn Option()` and calls to it
    // remain legal), and in M2 a function name does not declare a type.
    if edition == Edition::M2 {
        for record in &program.records {
            if record.name == "Option" || record.name == "Result" {
                return Err(reserved_type_name(&record.name_loc, &record.name));
            }
        }
        for variant in &program.variants {
            if variant.name == "Option" || variant.name == "Result" {
                return Err(reserved_type_name(&variant.name_loc, &variant.name));
            }
        }
    }

    let mut builder = LayoutBuilder {
        record_decls,
        variant_decls,
        functions,
        built_records: HashMap::new(),
        built_variants: HashMap::new(),
        built_options: HashMap::new(),
        stack: Vec::new(),
    };
    // Pre-collect Option inner types from annotations and signatures so
    // nested Option<Option<T>> types are built bottom-up without surprises.
    let mut option_inners: Vec<(Type, Location)> = Vec::new();
    collect_option_types(program, &mut option_inners);
    for (option_ty, loc) in option_inners {
        // `resolve_type` on `Type::Option(inner, _)` already resolves the
        // element type and builds (and caches) `Option<inner>` once. Passing
        // its resolved `HType` to `build_option` again would wrap a second
        // `Option<...>` layer (`Option<Option<inner>>`) and wrongly exceed
        // MAX_INLINE_BYTES near the layout limit.
        let _ = builder.resolve_type(option_ty, loc)?;
    }
    for record in &program.records {
        builder.visit_record(record)?;
    }
    for variant in &program.variants {
        builder.visit_variant(variant)?;
    }
    Ok(RecordTable {
        records: builder.built_records,
        variants: builder.built_variants,
        options: std::cell::RefCell::new(builder.built_options),
    })
}

/// Walks written types for `Option<T>` mentions, recursing into nested
/// `Option<Option<T>>`.
fn collect_option_types(program: &ast::Program, out: &mut Vec<(Type, Location)>) {
    fn visit(ty: Type, out: &mut Vec<(Type, Location)>) {
        if let Type::Option(inner, loc) = ty {
            visit(*inner, out);
            out.push((ty, loc));
        }
    }
    for record in &program.records {
        for field in &record.fields {
            visit(field.ty, out);
        }
    }
    for variant in &program.variants {
        for case in &variant.cases {
            if let Some((ty, _)) = case.payload {
                visit(ty, out);
            }
        }
    }
    for function in &program.functions {
        for param in &function.params {
            visit(param.ty, out);
        }
        if let Some(ty) = function.return_type {
            visit(ty, out);
        }
    }
}

fn align_to_word(bytes: u64) -> Option<u64> {
    bytes.checked_add(7).map(|v| (v / 8) * 8)
}

fn inline_size(ty: HType) -> u64 {
    match ty {
        HType::Int | HType::Bool => WORD_SIZE,
        HType::Record(record) => u64::from(record.size),
        HType::Variant(variant) => u64::from(variant.size),
        HType::Unit => 0,
    }
}

/// Depth-first layout computation over records, variants and `Option<T>`.
struct LayoutBuilder<'a> {
    record_decls: HashMap<&'a str, &'a ast::Record>,
    variant_decls: HashMap<&'a str, &'a ast::Variant>,
    functions: &'a HashMap<String, usize>,
    built_records: HashMap<String, &'static RecordType>,
    built_variants: HashMap<String, &'static VariantType>,
    built_options: HashMap<HType, &'static VariantType>,
    stack: Vec<StackEntry>,
}

fn option_total_size(inner: HType) -> Option<u32> {
    let payload_bytes = align_to_word(inline_size(inner))?;
    let total = WORD_SIZE.checked_add(payload_bytes)?;
    if total > u64::from(MAX_INLINE_BYTES) {
        return None;
    }
    Some(total as u32)
}

fn make_option_type(inner: HType, size: u32) -> &'static VariantType {
    let label = intern::intern(&format!("Option<{}>", inner.name()));
    intern::intern_variant_layout(
        vec![
            VariantCase {
                name: "None",
                tag: 0,
                payload: None,
            },
            VariantCase {
                name: "Some",
                tag: 1,
                payload: Some(inner),
            },
        ],
        |cases| VariantType {
            name: label,
            cases,
            size,
            align: VALUE_ALIGN,
            sample: "Option::None",
            builtin: true,
            builtin_name: Some("Option"),
        },
    )
}

fn result_total_size(ok: HType, err: HType) -> Option<u32> {
    let payload_bytes = align_to_word(inline_size(ok).max(inline_size(err)))?;
    let total = WORD_SIZE.checked_add(payload_bytes)?;
    if total > u64::from(MAX_INLINE_BYTES) {
        return None;
    }
    Some(total as u32)
}

fn make_result_type(ok: HType, err: HType, size: u32) -> &'static VariantType {
    let label = intern::intern(&format!("Result<{}, {}>", ok.name(), err.name()));
    let sample = intern::intern(&format!("Result::Err({})", sample_value(err)));
    intern::intern_variant_layout(
        vec![
            VariantCase {
                name: "Ok",
                tag: 0,
                payload: Some(ok),
            },
            VariantCase {
                name: "Err",
                tag: 1,
                payload: Some(err),
            },
        ],
        |cases| VariantType {
            name: label,
            cases,
            size,
            align: VALUE_ALIGN,
            sample,
            builtin: false,
            builtin_name: Some("Result"),
        },
    )
}

impl<'a> LayoutBuilder<'a> {
    fn resolve_type(&mut self, ty: Type, loc: Location) -> Result<HType, Diagnostic> {
        if let Type::Record(name, _) = ty
            && name == "Result"
        {
            return Err(result_arity(&loc, "a type name without `<T, E>`"));
        }
        self.resolve_type_inner(ty, loc, false)
    }

    fn resolve_type_inner(
        &mut self,
        ty: Type,
        loc: Location,
        via_option: bool,
    ) -> Result<HType, Diagnostic> {
        match ty {
            Type::Int => Ok(HType::Int),
            Type::Bool => Ok(HType::Bool),
            Type::Record(name, written_loc) => {
                let location = if written_loc.line == 1 && written_loc.column == 1 {
                    loc
                } else {
                    written_loc
                };
                self.resolve_named(name, location, via_option)
            }
            Type::Option(inner, location) => {
                let inner_h = self.resolve_type_inner(*inner, location, true)?;
                if is_result_type(inner_h) {
                    return Err(result_stored(&location, inner_h.name()));
                }
                let variant = self.build_option(inner_h, location)?;
                Ok(HType::Variant(variant))
            }
            Type::Result(_, _, location) => Err(result_stored(&location, "Result")),
        }
    }

    fn resolve_named(
        &mut self,
        name: &str,
        location: Location,
        via_option: bool,
    ) -> Result<HType, Diagnostic> {
        if let Some(position) = self.stack.iter().rposition(|entry| entry.label == name) {
            let pure_record_cycle = !via_option
                && self.stack[position..]
                    .iter()
                    .all(|entry| entry.pure_record && !entry.via_option);
            let mut parts: Vec<String> = self.stack[position..]
                .iter()
                .map(|entry| format!("`{}`", entry.label))
                .collect();
            parts.push(format!("`{name}`"));
            let path = parts.join(" -> ");
            if pure_record_cycle {
                return Err(recursive_layout(&location, &path));
            }
            return Err(recursive_variant_layout(&location, &path));
        }
        if let Some(record) = self.built_records.get(name) {
            return Ok(HType::Record(record));
        }
        if let Some(variant) = self.built_variants.get(name) {
            return Ok(HType::Variant(variant));
        }
        if let Some(decl) = self.record_decls.get(name).copied() {
            self.stack.push(StackEntry {
                label: decl.name.clone(),
                pure_record: true,
                via_option,
            });
            let result = self.layout_record(decl);
            self.stack.pop();
            return result.map(HType::Record);
        }
        if let Some(decl) = self.variant_decls.get(name).copied() {
            self.stack.push(StackEntry {
                label: decl.name.clone(),
                pure_record: false,
                via_option,
            });
            let result = self.layout_variant(decl);
            self.stack.pop();
            return result.map(HType::Variant);
        }
        Err(unknown_type(
            &location,
            name,
            self.functions.contains_key(name),
        ))
    }

    fn visit_record(&mut self, record: &'a ast::Record) -> Result<&'static RecordType, Diagnostic> {
        if let Some(built) = self.built_records.get(&record.name) {
            return Ok(*built);
        }
        self.stack.push(StackEntry {
            label: record.name.clone(),
            pure_record: true,
            via_option: false,
        });
        let result = self.layout_record(record);
        self.stack.pop();
        result
    }

    fn layout_record(
        &mut self,
        record: &'a ast::Record,
    ) -> Result<&'static RecordType, Diagnostic> {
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
            let ty = self.resolve_type(field.ty, field.name_loc)?;
            let size = inline_size(ty);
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
        let sample = self.record_sample(&record.name, &fields);
        let leaked: &'static RecordType =
            intern::intern_record_layout(fields, |fields| RecordType {
                name: intern::intern(&record.name),
                fields,
                size,
                align: VALUE_ALIGN,
                sample: intern::intern(&sample),
            });
        self.built_records.insert(record.name.clone(), leaked);
        Ok(leaked)
    }

    fn visit_variant(
        &mut self,
        variant: &'a ast::Variant,
    ) -> Result<&'static VariantType, Diagnostic> {
        if let Some(built) = self.built_variants.get(&variant.name) {
            return Ok(*built);
        }
        self.stack.push(StackEntry {
            label: variant.name.clone(),
            pure_record: false,
            via_option: false,
        });
        let result = self.layout_variant(variant);
        self.stack.pop();
        result
    }

    fn layout_variant(
        &mut self,
        variant: &'a ast::Variant,
    ) -> Result<&'static VariantType, Diagnostic> {
        let mut seen = HashSet::new();
        let mut cases = Vec::with_capacity(variant.cases.len());
        let mut payload_max: u64 = 0;
        for case in &variant.cases {
            if !seen.insert(case.name.as_str()) {
                return Err(duplicate_case(&case.name_loc, &variant.name, &case.name));
            }
            if cases.len() >= MAX_VARIANT_CASES {
                return Err(too_many_cases(
                    &case.name_loc,
                    &variant.name,
                    MAX_VARIANT_CASES,
                ));
            }
            let payload = match case.payload {
                Some((ty, loc)) => {
                    let payload_ty = self.resolve_type(ty, loc)?;
                    payload_max = payload_max.max(inline_size(payload_ty));
                    Some(payload_ty)
                }
                None => None,
            };
            cases.push(VariantCase {
                name: intern::intern(&case.name),
                tag: cases.len() as u32,
                payload,
            });
        }
        let payload_bytes = align_to_word(payload_max).ok_or_else(|| {
            layout_too_large(&variant.name_loc, &variant.name, None, MAX_INLINE_BYTES)
        })?;
        let total = WORD_SIZE.checked_add(payload_bytes).ok_or_else(|| {
            layout_too_large(&variant.name_loc, &variant.name, None, MAX_INLINE_BYTES)
        })?;
        if total > u64::from(MAX_INLINE_BYTES) {
            return Err(layout_too_large(
                &variant.name_loc,
                &variant.name,
                Some(total),
                MAX_INLINE_BYTES,
            ));
        }
        let first_sample = match cases.first() {
            Some(first) => match first.payload {
                Some(payload) => {
                    format!(
                        "{}::{}({})",
                        variant.name,
                        first.name,
                        sample_value(payload)
                    )
                }
                None => format!("{}::{}", variant.name, first.name),
            },
            None => format!("{}::{}", variant.name, "None"),
        };
        let leaked: &'static VariantType =
            intern::intern_variant_layout(cases, |cases| VariantType {
                name: intern::intern(&variant.name),
                cases,
                size: total as u32,
                align: VALUE_ALIGN,
                sample: intern::intern(&first_sample),
                builtin: false,
                builtin_name: None,
            });
        self.built_variants.insert(variant.name.clone(), leaked);
        Ok(leaked)
    }

    fn build_option(
        &mut self,
        inner: HType,
        location: Location,
    ) -> Result<&'static VariantType, Diagnostic> {
        if let Some(existing) = self.built_options.get(&inner) {
            return Ok(*existing);
        }
        self.layout_option(inner, location)
    }

    fn layout_option(
        &mut self,
        inner: HType,
        location: Location,
    ) -> Result<&'static VariantType, Diagnostic> {
        let Some(size) = option_total_size(inner) else {
            let total = WORD_SIZE.saturating_add(inline_size(inner));
            return Err(layout_too_large(
                &location,
                &format!("Option<{}>", inner.name()),
                Some(total),
                MAX_INLINE_BYTES,
            ));
        };
        let leaked = make_option_type(inner, size);
        self.built_options.insert(inner, leaked);
        Ok(leaked)
    }

    fn record_sample(&self, name: &str, fields: &[RecordField]) -> String {
        let parts: Vec<String> = fields
            .iter()
            .map(|field| format!("{}: {}", field.name, sample_value(field.ty)))
            .collect();
        format!("{name}({})", parts.join(", "))
    }
}
