//! Parsing of `<T: Copy>` type parameter declarations.
//!
//! Moved out of `parser/mod.rs` so type parameter name-collision rules live
//! next to the only place they apply.

use super::*;

impl Parser<'_> {
    /// Parses `<T: Copy>` after a generic function's name (M2 edition).
    ///
    /// A type parameter written in a type position shares its spelling with
    /// nominal type names (`Type::Record(name)`), so its name must not be a
    /// built-in sum/constraint name (`Copy`, `Option`, `Result`) or the name
    /// of any record or variant declared in the file (even one declared
    /// later). Without this rule `subst_type` would replace a record type
    /// reference with the monomorphized `T` and turn a record constructor
    /// call into a call to a template instance.
    pub(super) fn copy_type_param(&mut self) -> Result<TypeParam, Diagnostic> {
        self.expect(
            &TokenKind::Lt,
            Expected::plain("`<` after the function name"),
        )?;
        let (name, name_loc) =
            self.identifier(Expected::plain("a type parameter name after `<`"))?;
        self.check_type_param_name(&name, name_loc)?;
        self.expect(
            &TokenKind::Colon,
            Expected::plain("`:` and the `Copy` bound after the type parameter name"),
        )?;
        if !matches!(&self.peek().kind, TokenKind::Ident(bound) if bound == "Copy") {
            return Err(self.unexpected(Expected::plain(
                "the `Copy` bound (the only supported bound)",
            )));
        }
        let bound_loc = self.peek().location;
        self.bump(); // `Copy`
        if self.peek().kind != TokenKind::Gt {
            return Err(self.unexpected(Expected::plain(
                "`>` after `Copy` (only one `T: Copy` parameter is allowed)",
            )));
        }
        self.bump(); // `>`
        Ok(TypeParam {
            name,
            name_loc,
            bound_loc,
        })
    }

    fn check_type_param_name(&self, name: &str, loc: Location) -> Result<(), Diagnostic> {
        if name == "_" {
            return Err(Diagnostic::new(
                codes::E0201,
                loc,
                "expected a type parameter name after `<`, found `_`".to_string(),
                "`_` is a placeholder, not a type name that parameter and return positions can write."
                    .to_string(),
                "choose a type parameter name such as `T` or `Item`.".to_string(),
            ));
        }
        let clash = if matches!(name, "Copy" | "Option" | "Result") {
            Some(format!("built-in type or bound name `{name}`"))
        } else if self.records.contains_key(name) || self.variants.contains_key(name) {
            Some(format!("declared type `{name}`"))
        } else {
            None
        };
        if let Some(clash) = clash {
            return Err(Diagnostic::new(
                codes::E0201,
                loc,
                format!("type parameter name `{name}` conflicts with {clash}"),
                format!(
                    "a type parameter name is written in type positions alongside `{name}`, so sharing a name would make a type reference ambiguous."
                ),
                format!("choose a type parameter name other than `{name}`, such as `T` or `Item`."),
            ));
        }
        Ok(())
    }
}
