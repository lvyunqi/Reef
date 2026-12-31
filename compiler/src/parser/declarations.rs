//! Item, function, parameter and type-name parsing for `Parser`.
use super::*;

impl Parser<'_> {
    pub(in crate::parser) fn program(&mut self) -> Result<Program, Diagnostic> {
        let mut records = Vec::new();
        let mut variants = Vec::new();
        let mut functions = Vec::new();
        while self.peek().kind != TokenKind::Eof {
            if self.edition == Edition::M2
                && matches!(&self.peek().kind, TokenKind::Ident(name) if name == "record")
            {
                records.push(self.record_declaration()?);
                continue;
            }
            if self.edition == Edition::M2
                && matches!(&self.peek().kind, TokenKind::Ident(name) if name == "variant")
            {
                variants.push(self.variant_declaration()?);
                continue;
            }
            if self.peek().kind != TokenKind::Fn {
                return Err(
                    self.unexpected(Expected::plain(if self.edition == Edition::M2 {
                        "a declaration starting with `record`, `variant` or `fn`"
                    } else {
                        "a function definition starting with `fn`"
                    })),
                );
            }
            functions.push(self.function()?);
        }
        Ok(Program {
            records,
            variants,
            functions,
        })
    }

    /// Parses a top-level variant declaration (M2 edition):
    /// `variant Name { Case, Other(Type), ... }`, with one optional trailing
    /// comma in the nonempty case list (RFC 0007 REQ-006).
    pub(in crate::parser) fn variant_declaration(&mut self) -> Result<Variant, Diagnostic> {
        // The caller matched `variant` as an identifier in the M2 edition.
        self.bump();
        let (name, name_loc) = self.identifier(Expected::plain("a variant name"))?;
        self.expect(
            &TokenKind::LBrace,
            Expected::plain("`{` after the variant name"),
        )?;
        self.open_closers.push(Closer::Brace);
        let cases = self.variant_cases();
        self.open_closers.pop();
        let cases = cases?;
        self.expect(
            &TokenKind::RBrace,
            Expected::naming("`}` to close the variant", NamedCloser::Brace),
        )?;
        Ok(Variant {
            name,
            name_loc,
            cases,
        })
    }

    /// Parses the nonempty case list of a variant declaration, stopping
    /// before the closing `}`.
    pub(in crate::parser) fn variant_cases(&mut self) -> Result<Vec<VariantCase>, Diagnostic> {
        let mut cases = Vec::new();
        loop {
            let (name, name_loc) = self.identifier(Expected::plain("a case name"))?;
            let payload = if self.peek().kind == TokenKind::LParen {
                self.bump();
                let ty_loc = self.peek().location;
                let ty = self.type_name()?;
                self.expect(
                    &TokenKind::RParen,
                    Expected::plain("`)` after the case payload type"),
                )?;
                Some((ty, ty_loc))
            } else {
                None
            };
            cases.push(VariantCase {
                name,
                name_loc,
                payload,
            });
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::RBrace {
                        break;
                    }
                    if self.peek().kind == TokenKind::Eof {
                        return Err(self.unexpected(Expected::alternative(
                            "a case name or `}` to close the variant",
                        )));
                    }
                }
                TokenKind::RBrace => break,
                _ => {
                    return Err(self.unexpected(Expected::alternative("`,` or `}` after the case")));
                }
            }
        }
        Ok(cases)
    }

    /// Parses a top-level record declaration (M2 edition):
    /// `record Name { field: type, ... }`, with one optional trailing comma in
    /// the nonempty field list (RFC 0007 REQ-006).
    pub(in crate::parser) fn record_declaration(&mut self) -> Result<Record, Diagnostic> {
        // The caller matched `record` as an identifier in the M2 edition.
        self.bump();
        let (name, name_loc) = self.identifier(Expected::plain("a record name"))?;
        self.expect(
            &TokenKind::LBrace,
            Expected::plain("`{` after the record name"),
        )?;
        self.open_closers.push(Closer::Brace);
        let fields = self.record_fields();
        self.open_closers.pop();
        let fields = fields?;
        self.expect(
            &TokenKind::RBrace,
            Expected::naming("`}` to close the record", NamedCloser::Brace),
        )?;
        Ok(Record {
            name,
            name_loc,
            fields,
        })
    }

    /// Parses the nonempty field list of a record declaration, stopping at
    /// the closing `}` without consuming it.
    pub(in crate::parser) fn record_fields(&mut self) -> Result<Vec<RecordField>, Diagnostic> {
        let mut fields = Vec::new();
        loop {
            let (name, name_loc) = self.identifier(Expected::plain("a field name"))?;
            self.expect(
                &TokenKind::Colon,
                Expected::plain("`:` after the field name"),
            )?;
            let ty = self.type_name()?;
            fields.push(RecordField { name, name_loc, ty });
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::RBrace {
                        break;
                    }
                }
                TokenKind::RBrace => break,
                _ => {
                    return Err(
                        self.unexpected(Expected::alternative("`,` or `}` after the field"))
                    );
                }
            }
        }
        Ok(fields)
    }

    pub(in crate::parser) fn function(&mut self) -> Result<Function, Diagnostic> {
        self.expect(&TokenKind::Fn, Expected::plain("`fn`"))?;
        // `print` is a keyword, but declaring `fn print` is a semantic error
        // (E1003 at the name), not a syntax error, so accept it here.
        if self.peek().kind == TokenKind::Eof {
            return Err(self.function_name_eof());
        }
        let (name, name_loc) = match self.identifier(Expected::plain("a function name")) {
            Ok(named) => named,
            Err(_) if self.peek().kind == TokenKind::Print => {
                let location = self.peek().location;
                self.bump();
                ("print".to_string(), location)
            }
            Err(diagnostic) => return Err(diagnostic),
        };
        if self.peek().kind == TokenKind::Eof {
            return Err(self.function_signature_open_eof(&name));
        }
        let type_param = if self.edition == Edition::M2 && self.peek().kind == TokenKind::Lt {
            Some(self.copy_type_param()?)
        } else {
            None
        };
        self.expect(
            &TokenKind::LParen,
            Expected::plain("`(` after the function name"),
        )?;
        // The parameter list's closing parenthesis is owed from here until
        // the matching `)` is consumed, so an end-of-file error inside the
        // list (for example `fn main(x` missing its `:`) still names the
        // `)` the fix must add.
        self.open_closers.push(Closer::Body);
        self.open_closers.push(Closer::Paren);
        let parameters = self.parameter_list(&name);
        self.open_closers.pop();
        let params = parameters?;
        let is_main = name == "main";
        let has_parameters = !params.is_empty();
        let return_type = if self.peek().kind == TokenKind::Arrow {
            self.bump();
            if is_main && self.peek().kind == TokenKind::Eof {
                return Err(self.main_return_type_eof(has_parameters));
            }
            Some(self.return_type_name()?)
        } else {
            None
        };
        // At end of file a `main` that already declared parameters or a
        // return type cannot be completed into a legal program by appending
        // a body: the checker would reject it with E1006, so the help names
        // the removal instead.
        if is_main
            && self.peek().kind == TokenKind::Eof
            && (has_parameters || return_type.is_some())
        {
            return Err(self.main_body_open_eof(has_parameters, return_type.is_some()));
        }
        // The body sentinel is only owed until the body block starts; the
        // block itself records its own closing brace.
        self.open_closers.pop();
        let previous_main = self.function_is_main;
        let previous_returns = self.function_returns_value;
        let previous_return_type = self.function_return_type;
        let previous_block_depth = self.function_block_depth;
        let previous_main_params = self.function_main_has_parameters;
        let previous_main_return = self.function_main_has_return_type;
        self.function_is_main = is_main;
        self.function_returns_value = return_type.is_some();
        self.function_return_type = return_type;
        self.function_block_depth = 0;
        self.function_main_has_parameters = is_main && has_parameters;
        self.function_main_has_return_type = is_main && return_type.is_some();
        let saved_locals = std::mem::take(&mut self.locals);
        for param in &params {
            if let Some(hint) = self.hint_type(param.ty) {
                self.locals.push(param.name.clone(), hint);
            }
        }
        let body = self.block();
        self.locals = saved_locals;
        self.function_is_main = previous_main;
        self.function_returns_value = previous_returns;
        self.function_return_type = previous_return_type;
        self.function_block_depth = previous_block_depth;
        self.function_main_has_parameters = previous_main_params;
        self.function_main_has_return_type = previous_main_return;
        let body = body?;
        Ok(Function {
            name,
            name_loc,
            type_param,
            params,
            return_type,
            body,
        })
    }

    /// Parses a parameter list after its opening `(` and consumes the
    /// closing `)`.
    ///
    /// Split from `function` so the caller can record the owed `)` in
    /// `open_closers` across every early return from the list.
    pub(in crate::parser) fn parameter_list(
        &mut self,
        function_name: &str,
    ) -> Result<Vec<Param>, Diagnostic> {
        let is_main = function_name == "main";
        let mut params = Vec::new();
        if self.peek().kind == TokenKind::Eof {
            return Err(self.empty_parameter_list_eof(function_name));
        }
        if self.peek().kind != TokenKind::RParen {
            loop {
                self.parameter_head_eof(function_name, is_main, &params)?;
                let (param_name, param_loc) =
                    self.identifier(Expected::plain("a parameter name"))?;
                // `main` takes no parameters, so a list that has already
                // started a parameter cannot be completed into a legal
                // program: at end of file the help names the removal, which
                // is valid at the failure point and passes the checker
                // (REQ-072).
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("`:` after the parameter name"));
                }
                if !is_main && self.peek().kind == TokenKind::Eof {
                    if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
                        return Err(self.parameter_limit_at_eof(
                            function_name,
                            params.len(),
                            true,
                            "`:` after the parameter name",
                        ));
                    }
                    return Err(self.parameter_colon_eof());
                }
                self.expect(
                    &TokenKind::Colon,
                    Expected::plain("`:` after the parameter name"),
                )?;
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("a type, `Int` or `Bool`"));
                }
                if !is_main
                    && self.peek().kind == TokenKind::Eof
                    && params.len() >= MAX_FUNCTION_PARAMETERS as usize
                {
                    return Err(self.parameter_limit_at_eof(
                        function_name,
                        params.len(),
                        true,
                        "a type, `Int` or `Bool`",
                    ));
                }
                let ty = self.type_name()?;
                params.push(Param {
                    name: param_name,
                    name_loc: param_loc,
                    ty,
                });
                if is_main && self.peek().kind == TokenKind::Eof {
                    return Err(self.main_parameter_at_eof("`)` after the parameter list"));
                }
                if !is_main
                    && self.peek().kind == TokenKind::Eof
                    && params.len() > MAX_FUNCTION_PARAMETERS as usize
                {
                    return Err(self.parameter_limit_at_eof(
                        function_name,
                        params.len(),
                        true,
                        "`)` after the parameter list",
                    ));
                }
                if self.peek().kind == TokenKind::Comma {
                    self.bump();
                    // The M2 edition accepts one trailing comma before `)`;
                    // the M1 edition keeps falling through to the parameter
                    // name request at the `)`.
                    if self.edition == Edition::M2 && self.peek().kind == TokenKind::RParen {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(
            &TokenKind::RParen,
            Expected::naming("`)` after the parameter list", NamedCloser::Paren),
        )?;
        Ok(params)
    }

    /// Reports the end-of-file diagnostic owed before the next parameter
    /// name starts: `main` names the removal of the list, and any other
    /// function names a fresh parameter name unless the list has reached the
    /// limit. Returns `Ok(())` when the next token can start a parameter.
    pub(in crate::parser) fn parameter_head_eof(
        &self,
        function_name: &str,
        is_main: bool,
        params: &[Param],
    ) -> Result<(), Diagnostic> {
        if self.peek().kind != TokenKind::Eof {
            return Ok(());
        }
        if is_main {
            return Err(self.main_parameter_at_eof("a parameter name"));
        }
        if params.len() >= MAX_FUNCTION_PARAMETERS as usize {
            return Err(self.parameter_limit_at_eof(
                function_name,
                params.len(),
                false,
                "a parameter name",
            ));
        }
        Err(self.parameter_name_eof(function_name, params))
    }

    pub(in crate::parser) fn type_name(&mut self) -> Result<Type, Diagnostic> {
        match self.peek().kind {
            TokenKind::IntType => {
                self.bump();
                Ok(Type::Int)
            }
            TokenKind::BoolType => {
                self.bump();
                Ok(Type::Bool)
            }
            TokenKind::Ident(_) if self.edition == Edition::M2 => {
                self.record_type_name(Expected::plain("a type"))
            }
            _ => Err(
                self.unexpected(Expected::alternative(if self.edition == Edition::M2 {
                    "a type such as `Int`, `Bool`, a declared type name or `Option<...>`"
                } else {
                    "a type, `Int` or `Bool`"
                })),
            ),
        }
    }

    /// Parses a declared type name or `Option<T>` (M2 edition) at an
    /// identifier token. A reserved word is rejected as a name; whether a
    /// declared type name is a record or a variant is decided by the checker.
    pub(in crate::parser) fn record_type_name(
        &mut self,
        what: Expected,
    ) -> Result<Type, Diagnostic> {
        if let TokenKind::Ident(name) = &self.peek().kind
            && is_m2_reserved_name(name)
        {
            let word = name.clone();
            return Err(self.reserved_word(what, &word));
        }
        match &self.peek().kind {
            TokenKind::Ident(name) if name == "Option" => {
                let location = self.peek().location;
                self.bump();
                self.expect(
                    &TokenKind::Lt,
                    Expected::plain("`<` after `Option` (an optional type is written `Option<T>`)"),
                )?;
                let inner = self.type_name()?;
                if self.peek().kind == TokenKind::Ge {
                    // `Option<Int>=x` lexes `>=`; ask for a separating space
                    // rather than misreading `>` with an assignment `=`.
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `>` after the `Option` element type, found `>=`",
                        "the closing `>` of a type argument list must not be merged with `=` into `>=`.",
                        "put a space before `=` so `>` closes `Option<...>` and `=` assigns the value.",
                    ));
                }
                self.expect(
                    &TokenKind::Gt,
                    Expected::plain("`>` to close `Option<...>`"),
                )?;
                let inner_static: &'static Type = intern::intern_ast_type(inner);
                Ok(Type::Option(inner_static, location))
            }
            TokenKind::Ident(name) if name == "Result" && self.peek_at(1).kind == TokenKind::Lt => {
                let location = self.peek().location;
                self.bump(); // `Result`
                self.bump(); // `<`
                let ok_ty = self.type_name()?;
                if self.peek().kind != TokenKind::Comma {
                    // Wrong arity `Result<T>`: consume through the matching `>`
                    // so the surrounding declaration still parses and the
                    // checker reports E0201 for `Result`'s fixed arity.
                    self.consume_through_type_gt();
                    return Ok(Type::Record(intern::intern("Result"), location));
                }
                self.bump(); // `,`
                if self.peek().kind == TokenKind::Gt {
                    // Trailing comma `Result<T,>`: consume `>` and let sema
                    // report the arity error at `Result`.
                    self.bump();
                    return Ok(Type::Record(intern::intern("Result"), location));
                }
                let err_ty = self.type_name()?;
                if self.peek().kind == TokenKind::Ge {
                    return Err(Diagnostic::new(
                        codes::E0201,
                        self.peek().location,
                        "expected `>` after the `Result` type arguments, found `>=`",
                        "the closing `>` of a type argument list must not be merged with `=` into `>=`.",
                        "put a space before `=` so `>` closes `Result<T, E>` and `=` assigns the value.",
                    ));
                }
                self.expect(
                    &TokenKind::Gt,
                    Expected::plain("`>` to close `Result<T, E>`"),
                )?;
                let ok_static = intern::intern_ast_type(ok_ty);
                let err_static = intern::intern_ast_type(err_ty);
                Ok(Type::Result(ok_static, err_static, location))
            }
            TokenKind::Ident(name) => {
                let name = intern::intern(name);
                let location = self.peek().location;
                self.bump();
                Ok(Type::Record(name, location))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// Consumes tokens until one `>` closes a malformed type argument list
    /// (bounded so an unterminated list cannot consume past `;` or `}`).
    pub(in crate::parser) fn consume_through_type_gt(&mut self) {
        let mut depth = 0usize;
        while self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::Lt => {
                    depth += 1;
                    self.bump();
                }
                TokenKind::Gt => {
                    self.bump();
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                }
                TokenKind::Semicolon | TokenKind::RBrace if depth == 0 => return,
                _ => {
                    self.bump();
                }
            }
        }
    }

    pub(in crate::parser) fn identifier(
        &mut self,
        what: Expected,
    ) -> Result<(String, Location), Diagnostic> {
        // `discard` is a reserved word of the M2 edition (RFC 0007 REQ-002)
        // and `record` starts a record declaration there, so neither can
        // name a function, a parameter, a binding or an assignment target;
        // the M1 edition keeps both ordinary names.
        if self.edition == Edition::M2
            && let TokenKind::Ident(name) = &self.peek().kind
            && is_m2_reserved_name(name)
        {
            let word = name.clone();
            return Err(self.reserved_word(what, &word));
        }
        match &self.peek().kind {
            TokenKind::Ident(name) => {
                let name = name.clone();
                let location = self.peek().location;
                self.bump();
                Ok((name, location))
            }
            _ => Err(self.unexpected(what)),
        }
    }

    /// A function name for a completion sample that no declaration already
    /// uses, so the suggested prefix is not a duplicate definition.
    pub(in crate::parser) fn fresh_function_name(&self) -> String {
        // Try the short names first, then a numbered suffix; every
        // candidate is checked against the declarations, so the sample never
        // repeats an existing function name or the builtin `print`.
        for candidate in ["f", "g", "h", "i"] {
            if !self.declared.contains_key(candidate) {
                return candidate.to_string();
            }
        }
        for number in 2usize.. {
            let candidate = format!("f{number}");
            if !self.declared.contains_key(&candidate) {
                return candidate;
            }
        }
        unreachable!("an unused function name always exists")
    }

    /// A parameter name for a completion sample that the function does not
    /// already declare, so the suggested prefix is not a duplicate name.
    pub(in crate::parser) fn fresh_parameter_sample(&self, params: &[Param]) -> String {
        // Try the short names first, then numbered ones, checking every
        // candidate against the parameters the list already declares.
        for candidate in ["y", "z", "w"] {
            if !params.iter().any(|param| param.name == candidate) {
                return format!("{candidate}: Int");
            }
        }
        for number in 2usize.. {
            let candidate = format!("y{number}");
            if !params.iter().any(|param| param.name == candidate) {
                return format!("{candidate}: Int");
            }
        }
        unreachable!("an unused parameter name always exists")
    }
}
