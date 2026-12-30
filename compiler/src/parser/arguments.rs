//! Argument list parsing for the parser.
//!
//! `arguments` parses one call's argument list and hands the end-of-file
//! completion to the helpers in `argument_help`.

use super::*;

impl Parser<'_> {
    /// Parses the argument list of a call after its opening `(` and consumes
    /// the closing `)`.
    ///
    /// Returns the arguments, the location of the closing `)` and the number
    /// of levels the call adds below the level it is parsed at: a call with
    /// no arguments adds none, and a call with arguments adds one above its
    /// tallest argument.
    pub(super) fn arguments(
        &mut self,
        callee: &str,
    ) -> Result<(Vec<Expr>, Location, u32), Diagnostic> {
        let mut args = Vec::new();
        let outer_is_operand = self
            .enclosing_constraint()
            .is_some_and(|constraint| constraint.origin == ConstraintOrigin::Operand);
        let outer = self.enclosing_requirement();
        let result = self.call_result_type(callee);
        self.open_closers.push(Closer::Paren);
        let paren_index = self.open_closers.len() - 1;
        self.calls.push(CallFrame {
            callee: callee.to_string(),
            argument_index: None,
            result,
            outer,
            outer_is_operand,
            paren_index,
            arg_types: Vec::new(),
            arg_operand_mismatches: Vec::new(),
            arg_operand_mismatch: None,
        });
        if self.peek().kind == TokenKind::RParen {
            let close_loc = self.peek().location;
            self.bump();
            self.calls.pop();
            self.open_closers.pop();
            return Ok((args, close_loc, 0));
        }
        // A call cut off right after its opening `(` names what the callee
        // still needs: a zero-parameter callee only closes the list, a
        // declared callee names the remaining arguments, and an unknown one
        // keeps the ordinary expression request.
        if self.peek().kind == TokenKind::Eof {
            let diagnostic = self.empty_argument_list_eof(callee);
            self.calls.pop();
            self.open_closers.pop();
            return Err(diagnostic);
        }
        let mut tallest = 0u32;
        let close_loc;
        loop {
            let (arg, height) = match self.parse_argument(args.len()) {
                Ok(found) => found,
                Err(diagnostic) => {
                    self.calls.pop();
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            };
            tallest = tallest.max(height);
            let arg_type = self.static_type(&arg);
            if let Some(frame) = self.calls.last_mut() {
                frame.arg_types.push(arg_type);
                frame
                    .arg_operand_mismatches
                    .push(frame.arg_operand_mismatch);
            }
            args.push(arg);
            match self.argument_separator(args.len()) {
                Ok(Some(location)) => {
                    close_loc = location;
                    break;
                }
                Ok(None) => {}
                Err(diagnostic) => {
                    self.calls.pop();
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            }
        }
        self.calls.pop();
        self.open_closers.pop();
        Ok((args, close_loc, 1 + tallest))
    }

    /// Parses the named field list of a record construction (M2 edition)
    /// after its opening `(` and consumes the closing `)`. Returns the field
    /// initializers in written order, the location of the closing `)` and the
    /// number of levels the construction adds below the level it is parsed
    /// at. One trailing comma is accepted (RFC 0007 REQ-006).
    pub(super) fn named_arguments(
        &mut self,
        record: &str,
    ) -> Result<(Vec<FieldInit>, Location, u32), Diagnostic> {
        let mut fields = Vec::new();
        let outer_is_operand = self
            .enclosing_constraint()
            .is_some_and(|constraint| constraint.origin == ConstraintOrigin::Operand);
        let outer = self.enclosing_requirement();
        self.open_closers.push(Closer::Paren);
        let paren_index = self.open_closers.len() - 1;
        self.calls.push(CallFrame {
            callee: record.to_string(),
            argument_index: None,
            result: None,
            outer,
            outer_is_operand,
            paren_index,
            arg_types: Vec::new(),
            arg_operand_mismatches: Vec::new(),
            arg_operand_mismatch: None,
        });
        let mut tallest = 0u32;
        let close_loc;
        loop {
            let result = self.named_field(record, fields.len()).and_then(|field| {
                tallest = tallest.max(field.1);
                let arg_type = self.static_type(&field.0.value);
                if let Some(frame) = self.calls.last_mut() {
                    frame.arg_types.push(arg_type);
                    frame
                        .arg_operand_mismatches
                        .push(frame.arg_operand_mismatch);
                }
                let field = field.0;
                fields.push(field);
                self.field_separator()
            });
            match result {
                Ok(Some(location)) => {
                    close_loc = location;
                    break;
                }
                Ok(None) => {}
                Err(diagnostic) => {
                    self.calls.pop();
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            }
        }
        self.calls.pop();
        self.open_closers.pop();
        Ok((fields, close_loc, 1 + tallest))
    }

    /// Parses one `name: value` field initializer at `index` with the field
    /// slot constraint pushed when the record's declaration is pre-scanned.
    fn named_field(&mut self, record: &str, index: usize) -> Result<(FieldInit, u32), Diagnostic> {
        let (name, name_loc) = self.identifier(Expected::plain("a field name"))?;
        self.expect(
            &TokenKind::Colon,
            Expected::plain("`:` after the field name"),
        )?;
        let slot = self
            .records
            .get(record)
            .and_then(|sig| sig.fields.get(index))
            .and_then(|(_, ty)| self.hint_type(*ty));
        self.constraints.push(Constraint {
            required: slot,
            origin: ConstraintOrigin::Argument,
        });
        if let Some(frame) = self.calls.last_mut() {
            frame.argument_index = Some(index);
            frame.arg_operand_mismatch = None;
        }
        let value = self.expression_height();
        if let Some(frame) = self.calls.last_mut() {
            frame.argument_index = None;
        }
        self.constraints.pop();
        let (value, height) = value?;
        Ok((
            FieldInit {
                name,
                name_loc,
                value,
            },
            height,
        ))
    }

    /// Consumes the separator after a field initializer. Returns `Some` with
    /// the closing `)` location when the list ends and `None` when another
    /// field follows. One trailing comma before `)` is accepted (M2).
    fn field_separator(&mut self) -> Result<Option<Location>, Diagnostic> {
        match self.peek().kind {
            TokenKind::Comma => {
                self.bump();
                if self.peek().kind == TokenKind::Eof {
                    return Err(self.unexpected(Expected::plain("a field name")));
                }
                if self.peek().kind == TokenKind::RParen {
                    let close_loc = self.peek().location;
                    self.bump();
                    return Ok(Some(close_loc));
                }
                Ok(None)
            }
            TokenKind::RParen => {
                let close_loc = self.peek().location;
                self.bump();
                Ok(Some(close_loc))
            }
            _ => Err(self.unexpected(Expected::alternative(
                "`,` or `)` after a field initializer",
            ))),
        }
    }

    /// Parses one call argument at `index` with its parameter slot constraint
    /// pushed and the frame's pending operand mismatch marked for the
    /// expression. The caller pops the call frame and closer on error.
    fn parse_argument(&mut self, index: usize) -> Result<(Expr, u32), Diagnostic> {
        let slot = self.current_callee().and_then(|callee| {
            self.declared
                .get(callee)
                .and_then(|sig| sig.params.get(index).and_then(|ty| self.hint_type(*ty)))
        });
        self.constraints.push(Constraint {
            required: slot,
            origin: ConstraintOrigin::Argument,
        });
        if let Some(frame) = self.calls.last_mut() {
            frame.argument_index = Some(index);
            frame.arg_operand_mismatch = None;
        }
        let arg_result = self.expression_height();
        if let Some(frame) = self.calls.last_mut() {
            frame.argument_index = None;
        }
        self.constraints.pop();
        arg_result
    }

    /// Consumes the separator after an argument: `,` continues the list, `)`
    /// ends it, and anything else is the separator error. Returns the location
    /// of the closing `)` when the list ends, or `None` when another
    /// argument follows.
    fn argument_separator(&mut self, args_len: usize) -> Result<Option<Location>, Diagnostic> {
        match self.peek().kind {
            TokenKind::Comma => {
                self.bump();
                if self.peek().kind == TokenKind::Eof {
                    return Err(self.trailing_comma_eof(args_len));
                }
                // The M2 edition accepts one trailing comma before `)`;
                // the M1 edition keeps asking for the next argument.
                if self.edition == Edition::M2 && self.peek().kind == TokenKind::RParen {
                    let close_loc = self.peek().location;
                    self.bump();
                    return Ok(Some(close_loc));
                }
                Ok(None)
            }
            TokenKind::RParen => {
                let close_loc = self.peek().location;
                self.bump();
                Ok(Some(close_loc))
            }
            _ => {
                let token = self.peek().clone();
                Err(if token.kind == TokenKind::Eof {
                    self.argument_list_eof(args_len)
                } else {
                    Diagnostic::new(
                        codes::E0201,
                        token.location,
                        format!(
                            "expected `,` or `)` after an argument, found {}",
                            describe(&token.kind)
                        ),
                        "the grammar of Reef does not allow this token here.",
                        "add `)` to close the argument list, or add `,` and another argument."
                            .to_string(),
                    )
                })
            }
        }
    }
}
