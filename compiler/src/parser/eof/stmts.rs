//! Statement-, binding- and parameter-level end-of-file diagnostics.
//! Split out of `eof.rs` to keep end-of-file completion modules cohesive.

use super::*;

impl Parser<'_> {
    /// The end-of-file diagnostic for a missing `{` that starts a block: an
    /// illegal `main` signature names the removal, a value-returning
    /// function names the tail value and the closers its nested block still
    /// owes, and any other block only closes the brace it asked for.
    pub(in crate::parser) fn block_start_eof(&self) -> Diagnostic {
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `{` to start a block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                    self.main_signature_removal()
                ),
            );
        }
        if self.function_returns_value {
            let (declared, sample) = self.declared_tail_names();
            if self.function_block_depth == 0 {
                return Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "write `{{ {sample} }}` to start the block and give the function a tail value of type `{declared}`."
                    ),
                );
            }
            // A block nested in a value-returning body (the body of an
            // `if`, `while`, `loop` or `else`) still owes its own
            // `{ }`, every inner block's closer, the function's tail
            // value and the function body's `}`.
            let inner = self.function_block_depth as usize - 1;
            let inner_text = if inner == 0 {
                String::new()
            } else if inner == 1 {
                ", close the inner block with `}`".to_string()
            } else {
                format!(", close {inner} inner blocks with {}", close_braces(inner))
            };
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `{` to start a block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "write `{{ }}` for the block{inner_text}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                ),
            );
        }
        self.unexpected_with(Expected::plain("`{` to start a block"), &[Closer::Brace])
    }

    /// The end-of-file diagnostic for a missing `}` that closes a block: an
    /// illegal `main` signature names the removal, a value-returning body
    /// without a tail value names the tail and the inner closers, and any
    /// other block only closes its innermost brace.
    pub(in crate::parser) fn block_close_eof(&self) -> Diagnostic {
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `}` to close the block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                    self.main_signature_removal()
                ),
            );
        }
        // A value-returning function body with no tail value at
        // all would force E1107 if closed as is: name the tail
        // value and the closer. A nested block also needs its
        // own closer before the function's tail.
        if self.function_returns_value {
            let (declared, sample) = self.declared_tail_names();
            let inner = self.function_block_depth.saturating_sub(1) as usize;
            if inner > 0 {
                return Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `}` to close the block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "close the inner block{} with {}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`.",
                        if inner == 1 { "" } else { "s" },
                        close_braces(inner)
                    ),
                );
            }
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `}` to close the block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`, or write `return {sample};` and close the block with `}}`."
                ),
            );
        }
        self.unexpected(Expected::naming(
            "`}` to close the block",
            NamedCloser::Brace,
        ))
    }

    /// The end-of-file diagnostic for a `let` cut off right after the
    /// keyword: the missing name, `=`, initializer and `;` are named
    /// together.
    pub(in crate::parser) fn let_name_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a variable name after `let`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write a variable name, `=`, an initializer and `;` for this `let`",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for a `let` cut off right after `:`: the
    /// missing type, `=`, initializer and `;` are named together.
    pub(in crate::parser) fn let_type_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a type, `Int` or `Bool`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write a type, `=`, an initializer and `;` for this `let`",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for an M2 `discard` cut off right after the
    /// keyword (RFC 0007 REQ-002): the expression and the statement's `;`
    /// are named together, and the open blocks still close with `}`.
    pub(in crate::parser) fn discard_expression_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected an expression after `discard`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write an expression and `;` for the `discard` statement",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for a `let` initializer: an annotated
    /// binding whose initializer has another type names the replacement,
    /// and a unit initializer names the statement move. `None` when the
    /// generic `;` completion applies.
    pub(in crate::parser) fn let_initializer_eof(
        &self,
        init: &Expr,
        ty: Option<Type>,
    ) -> Option<Diagnostic> {
        if self.edition == Edition::M2 && super::super::missing_else_in_value_if(init) {
            return Some(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `else` branch or `;` after the `let` initializer, found end of file",
                "a value-producing `if` initializer must have both branches to produce a value.",
                "add an `else` branch that produces a value, then write `;` and close the block with `}` at the end of the file.".to_string(),
            ));
        }
        if let Some(annotation) = ty {
            let mismatch = matches!(
                (self.static_type(init), annotation),
                (Some(HType::Int), Type::Bool) | (Some(HType::Bool), Type::Int)
            );
            if mismatch {
                let declared = annotation.name();
                let sample = match annotation {
                    Type::Int => "0",
                    Type::Bool => "false",
                    Type::Record(..) | Type::Option(..) | Type::Result(..) => {
                        self.type_sample(annotation)
                    }
                };
                // The sentence names two edits: the initializer is replaced
                // with the sample value, and the owed `;` and closers follow
                // at the end of the file. The append comes from the same owed
                // closer walk that renders the sentence, so the two actions
                // cannot disagree with it; a completion the shared tail and
                // declaration rules refuse to append (a value-returning body
                // still owes its tail, an illegal `main` fails the
                // declaration checks) records no action, because the
                // replacement alone would leave the program rejected.
                let suffix = format!(
                    "replace the initializer with a value of type `{declared}` (such as `{sample}`) and write `;` after the `let` initializer"
                );
                // The initializer's own `;` has already been popped from
                // the closer stack, so the suffix names it and the append
                // starts with that character; only the enclosing closers
                // below it come from the shared owed-closer walk.
                let (owed, tail) = self.completion_owed(&self.open_closers, None, &[], 0);
                let illegal_main =
                    self.function_main_has_parameters || self.function_main_has_return_type;
                let append = if !tail && !illegal_main && self.program_declares_legal_main() {
                    AppendRepair::closing_text(";", &owed)
                } else {
                    None
                };
                let diagnostic = Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `;` after the `let` initializer, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help(Expected::plain(""), &suffix, &[]),
                );
                return Some(match append {
                    Some(text) => diagnostic
                        .with_repair(RepairAction::Replace {
                            start: init.span.start,
                            end: init.span.end,
                            text: sample.to_string(),
                        })
                        .with_repair(RepairAction::Append { text }),
                    None => diagnostic,
                });
            }
        }
        if matches!(self.static_type(init), Some(HType::Unit)) {
            return self.let_unit_init_eof(init, ty);
        }
        None
    }

    fn let_unit_init_eof(&self, init: &Expr, ty: Option<Type>) -> Option<Diagnostic> {
        let (declared, sample) = match ty {
            Some(Type::Int) => ("Int", "0"),
            Some(Type::Bool) => ("Bool", "false"),
            Some(ty @ (Type::Record(..) | Type::Option(..) | Type::Result(..))) => {
                (ty.name(), self.type_sample(ty))
            }
            None => ("Int", "0"),
        };
        let suffix = match value_kind(init) {
            ExprKind::Print { .. } => format!(
                "write `;` after the `print` statement, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
            ),
            ExprKind::Call { .. } => format!(
                "write `;` after the call, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
            ),
            _ => format!(
                "replace the initializer with a value of type `{declared}` (such as `{sample}`)"
            ),
        };
        return Some(Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `;` after the `let` initializer, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(Expected::plain(""), &suffix, &[]),
        ));
        None
    }

    /// The end-of-file diagnostic for a function name cut off right after
    /// `fn`: the sample names a fresh name, the parameter list and body.
    pub(in crate::parser) fn function_name_eof(&self) -> Diagnostic {
        let sample = self.fresh_function_name();
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a function name, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "write a function name such as `{sample}`, then `() {{ }}` for its parameter list and body at the end of the file."
            ),
        )
    }

    /// The end-of-file diagnostic for a function name whose `(` is missing
    /// at the end of the file. A `main` declaration is the whole program, so
    /// appending the empty parameter list and body is the complete repair the
    /// help names; any other name still needs a `main` function elsewhere.
    /// The append is recorded only when the pre-scan has not already seen a
    /// `main` declaration (a second one would fail E1003) and found no
    /// declaration error, because those fail before any body is checked.
    pub(in crate::parser) fn function_signature_open_eof(&self, name: &str) -> Diagnostic {
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `(` after the function name, found end of file",
            "the grammar of Reef does not allow this token here.",
            if name == "print" {
                "rename the function away from the reserved builtin `print` and write `() { }` after the new name at the end of the file."
                    .to_string()
            } else {
                format!(
                    "write `() {{ }}` after the function name at the end of the file; `{name}` still needs a parameter list and a body."
                )
            },
        );
        if name == "main" && self.declarations_ok && self.main_declarations == 0 {
            diagnostic.with_repair(RepairAction::Append {
                text: "() { }".to_string(),
            })
        } else {
            diagnostic
        }
    }

    /// The end-of-file diagnostic for a `main` return type cut off right
    /// after `->`.
    pub(in crate::parser) fn main_return_type_eof(&self, has_parameters: bool) -> Diagnostic {
        let what = if has_parameters {
            "remove the parameter list and the `->` return type"
        } else {
            "remove the `->` return type"
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a type, `Int` or `Bool`, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
            ),
        )
    }

    /// The end-of-file diagnostic for a `main` whose body `{` is missing
    /// after parameters or a return type.
    pub(in crate::parser) fn main_body_open_eof(
        &self,
        has_parameters: bool,
        has_return_type: bool,
    ) -> Diagnostic {
        let what = if has_parameters && has_return_type {
            "remove the parameter list and the `->` return type"
        } else if has_parameters {
            "remove the parameter list"
        } else {
            "remove the `->` return type"
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `{` to start a block, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
            ),
        )
    }

    /// The end-of-file diagnostic for a parameter list cut off right after
    /// its opening `(`: the empty list closes and the body follows. For
    /// `main` the appended `)` and body complete the whole program, so the
    /// diagnostic also records that append action, unless the pre-scan saw a
    /// declaration error or an already-seen `main` (a second one would fail
    /// E1003).
    pub(in crate::parser) fn empty_parameter_list_eof(&self, function_name: &str) -> Diagnostic {
        let help = if function_name == "main" {
            "write `)` to close the parameter list at the end of the file, then `{}` for the body; `main` takes no parameters."
                .to_string()
        } else if function_name == "print" {
            "rename the function away from the reserved builtin `print`, then write `)` to close the empty parameter list at the end of the file and `{}` for the body."
                .to_string()
        } else {
            "write `)` to close the empty parameter list at the end of the file, then `{}` for the body."
                .to_string()
        };
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        );
        if function_name == "main" && self.declarations_ok && self.main_declarations == 0 {
            diagnostic.with_repair(RepairAction::Append {
                text: ") { }".to_string(),
            })
        } else {
            diagnostic
        }
    }

    /// The end-of-file diagnostic for a missing parameter name in a
    /// non-`main` list that still has room for another parameter.
    pub(in crate::parser) fn parameter_name_eof(
        &self,
        function_name: &str,
        params: &[Param],
    ) -> Diagnostic {
        let help = if function_name == "print" {
            format!(
                "rename the function away from the reserved builtin `print`, then write a parameter name with a type such as `{}`, `)` and `{{ }}` for the body at the end of the file.",
                self.fresh_parameter_sample(params)
            )
        } else {
            format!(
                "write a parameter name with a type such as `{}`, then `)` and `{{ }}` for the body at the end of the file.",
                self.fresh_parameter_sample(params)
            )
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// The end-of-file diagnostic for a parameter name whose `:` is missing.
    pub(in crate::parser) fn parameter_colon_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `:` after the parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            "write `:` after the parameter name at the end of the file with a type such as `Int`, then `)` to close the parameter list and write `{ }` for the body."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for a non-`main` parameter list that
    /// already reached the limit of REQ-042: adding another parameter would
    /// fail `E0205`, so the help names the removal that leaves a legal
    /// declaration.
    ///
    /// `extra_started` is whether the next parameter has begun (its name or
    /// `: type` is already written); removing only the comma would then leave
    /// that parameter in the list. `given` is how many parameters are already
    /// complete, so an already-oversized list names removing the excess ones.
    pub(in crate::parser) fn parameter_limit_at_eof(
        &self,
        function_name: &str,
        given: usize,
        extra_started: bool,
        what: &str,
    ) -> Diagnostic {
        let rename = if function_name == "print" {
            "rename the function away from the reserved builtin `print`, and "
        } else {
            ""
        };
        let removal = if given > MAX_FUNCTION_PARAMETERS as usize {
            format!("remove the extra parameters past the limit of {MAX_FUNCTION_PARAMETERS}")
        } else if extra_started {
            format!(
                "remove the `,` and the extra parameter past the limit of {MAX_FUNCTION_PARAMETERS}"
            )
        } else {
            "remove the `,` after the last parameter".to_string()
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found end of file"),
            "the grammar of Reef does not allow this token here.",
            format!(
                "{rename}{removal}, then write `)` to close the parameter list and `{{ }}` for the body at the end of the file; a function declaration may have at most {MAX_FUNCTION_PARAMETERS} parameters."
            ),
        )
    }

    /// The end-of-file diagnostic for an error inside a `main` parameter
    /// list once a parameter has started.
    ///
    /// Completing `fn main(x` into `fn main(x: Int) { }` leaves a program
    /// the checker rejects with `E1006`, so the help names the removal
    /// instead (REQ-072).
    pub(in crate::parser) fn main_parameter_at_eof(&self, what: &str) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found {}", describe(&self.peek().kind)),
            "the grammar of Reef does not allow this token here.",
            "remove the parameter list at the end of the file and write `fn main() { }`; `main` takes no parameters."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for a `let` whose name (and optional type)
    /// is followed by end of file before `=`: the initializer and `;` are
    /// still owed, and every open block closer follows them.
    pub(in crate::parser) fn let_equals_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `=` after the variable name, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write `=` and an initializer, then `;` for this `let`",
                &[],
            ),
        )
    }

    /// The non-end-of-file diagnostic for a `let` whose name is followed by
    /// a token other than `=`.
    pub(in crate::parser) fn let_equals_expected_at(&self, token: &Token) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!(
                "expected `=` after the variable name, found {}",
                describe(&token.kind)
            ),
            "the grammar of Reef does not allow this token here.",
            "write `=` and an initializer here; a `let` binding must have a value, or remove the declaration."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for `print` cut off before its `(`.
    pub(in crate::parser) fn print_keyword_eof(&mut self) -> Diagnostic {
        let (help, repair) = self.eof_print_keyword_help();
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `(` after `print`, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        );
        match repair {
            Some(action) => diagnostic.with_repair(action),
            None => diagnostic,
        }
    }

    /// The end-of-file diagnostic for a parenthesised expression whose `)`
    /// is missing, when the surrounding position names a completion; `None`
    /// when the position has nothing to add and the ordinary request stands.
    pub(in crate::parser) fn group_close_eof(&self, inner: &Expr) -> Option<Diagnostic> {
        let help = self.eof_group_end_help(inner);
        if help.is_empty() {
            return None;
        }
        Some(Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `)` to close the parenthesised expression, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        ))
    }
}
