//! Argument list parsing for the parser.
//!
//! `arguments` parses one call's argument list and hands the end-of-file
//! completion to the helpers in `argument_help`.

use super::*;

impl Parser<'_> {
    /// Parses the argument list of a call after its opening `(` and consumes
    /// the closing `)`.
    ///
    /// Returns the arguments and the number of levels the call adds below the
    /// level it is parsed at: a call with no arguments adds none, and a call
    /// with arguments adds one above its tallest argument.
    pub(super) fn arguments(&mut self, callee: &str) -> Result<(Vec<Expr>, u32), Diagnostic> {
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
            self.bump();
            self.calls.pop();
            self.open_closers.pop();
            return Ok((args, 0));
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
        loop {
            let slot = self.current_callee().and_then(|callee| {
                let index = args.len();
                self.declared.get(callee).and_then(|sig| {
                    sig.params.get(index).map(|ty| match ty {
                        Type::Int => HType::Int,
                        Type::Bool => HType::Bool,
                    })
                })
            });
            self.constraints.push(Constraint {
                required: slot,
                origin: ConstraintOrigin::Argument,
            });
            if let Some(frame) = self.calls.last_mut() {
                frame.argument_index = Some(args.len());
                frame.arg_operand_mismatch = None;
            }
            let arg_result = self.expression_height();
            if let Some(frame) = self.calls.last_mut() {
                frame.argument_index = None;
            }
            self.constraints.pop();
            let (arg, height) = match arg_result {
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
            match self.peek().kind {
                TokenKind::Comma => {
                    self.bump();
                    if self.peek().kind == TokenKind::Eof {
                        let diagnostic = self.trailing_comma_eof(args.len());
                        self.calls.pop();
                        self.open_closers.pop();
                        return Err(diagnostic);
                    }
                }
                TokenKind::RParen => {
                    self.bump();
                    break;
                }
                _ => {
                    let token = self.peek().clone();
                    let diagnostic = if token.kind == TokenKind::Eof {
                        self.argument_list_eof(args.len())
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
                    };
                    self.calls.pop();
                    self.open_closers.pop();
                    return Err(diagnostic);
                }
            }
        }
        self.calls.pop();
        self.open_closers.pop();
        Ok((args, 1 + tallest))
    }
}
