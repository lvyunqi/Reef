//! End-of-file help for returns, value tails and argument lists.
use super::*;

impl Parser<'_> {
    /// The end-of-file diagnostic for a call cut off right after its opening
    /// `(`, naming what the callee still needs.
    pub(in crate::parser) fn empty_argument_list_eof(&self, callee: &str) -> Diagnostic {
        let (help, repair) = self.eof_empty_argument_list_help(callee);
        let location = self.peek().location;
        let diagnostic = Diagnostic::new(
            codes::E0201,
            location,
            "expected an expression, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        );
        match repair {
            Some(action) => diagnostic.with_repair(action),
            None => diagnostic,
        }
    }

    /// The end-of-file diagnostic for a trailing comma cut off at the end of
    /// the file, naming the missing argument or the comma removal.
    pub(in crate::parser) fn trailing_comma_eof(&self, args_len: usize) -> Diagnostic {
        let base = self.eof_trailing_comma_help(args_len);
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected an expression, found end of file",
            "the grammar of Reef does not allow this token here.",
            base,
        )
    }

    /// The end-of-file diagnostic for an argument list cut off after an
    /// argument, naming the remaining parameters and closers.
    pub(in crate::parser) fn argument_list_eof(&self, args_len: usize) -> Diagnostic {
        let help = self.eof_argument_list_help(args_len);
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `,` or `)` after an argument, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// The end-of-file diagnostic for a block statement or tail expression:
    /// the completion says whether to close the block or terminate the
    /// statement, and a value tail names the function's return value.
    pub(in crate::parser) fn value_tail_eof(&self, expr: &Expr) -> Diagnostic {
        let what = "`;` after the statement or `}` to close the block";
        let help = self.eof_value_tail_help(expr);
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found end of file"),
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// The end-of-file diagnostic for a function return type cut off right
    /// after `->`.
    pub(in crate::parser) fn return_type_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a type, `Int` or `Bool`, found end of file",
            "the grammar of Reef does not allow this token here.",
            "write `Int { 0 }` or `Bool { true }` after `->` at the end of the file to name the declared return type with a matching body, or remove the whole `->` return type and write `{ }` for the body."
                .to_string(),
        )
    }

    /// The removal edit for an illegal `main` signature at end of file.
    pub(in crate::parser) fn main_signature_removal(&self) -> &'static str {
        if self.function_main_has_parameters && self.function_main_has_return_type {
            "remove the parameter list and the `->` return type"
        } else if self.function_main_has_parameters {
            "remove the parameter list"
        } else {
            "remove the `->` return type"
        }
    }

    /// The end-of-file diagnostic for a `return` keyword cut off right after
    /// it: a bare `return;` in a function that declares a return type would
    /// leave E1107, so the help names a value instead.
    pub(in crate::parser) fn return_keyword_eof(&self) -> Diagnostic {
        let location = self.peek().location;
        let ordinary = if self.function_returns_value {
            "write a value followed by `;` after `return`, because this function declares a return type"
        } else {
            "write `;` after `return` for a bare return, or a value followed by `;` only in a function that declares a return type"
        };
        let help = self.eof_help(Expected::plain(""), ordinary, &[]);
        Diagnostic::new(
            codes::E0201,
            location,
            "expected an expression, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// The end-of-file diagnostic for a `return` value that still owes its
    /// `;`: the tail help names the returned value's own completion.
    pub(in crate::parser) fn return_semicolon_eof(&self, value: &Expr) -> Diagnostic {
        let tail = self.after_return_value_eof(value);
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `;`, found end of file",
            "the grammar of Reef does not allow this token here.",
            tail,
        )
    }

    /// Help for `return` with its value followed by end of file: the value's
    /// type must fit the declared return type, and a unit or `main` return
    /// cannot carry a value at all.
    pub(in crate::parser) fn after_return_value_eof(&self, value: &Expr) -> String {
        let declared = self
            .function_return_type
            .map(|ty| ty.name())
            .unwrap_or("declared");
        let sample = match self.function_return_type {
            Some(Type::Bool) => "true",
            Some(ty @ (Type::Record(..) | Type::Option(..) | Type::Result(..))) => {
                self.type_sample(ty)
            }
            _ => "0",
        };
        // The closers inside the function body, excluding the body's own
        // `}` (the first brace in the stack) and the ReturnValue marker.
        let mut inner: Vec<&'static str> = Vec::new();
        for closer in self.open_closers.iter().skip(1).rev() {
            match closer {
                Closer::Brace => inner.push("`}`"),
                Closer::Paren | Closer::GroupParen => inner.push("`)`"),
                Closer::Semicolon | Closer::Stmt => inner.push("`;`"),
                Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => {}
            }
        }
        let nested = self.function_block_depth > 1;
        let inner_closers = if inner.is_empty() {
            "the inner open blocks".to_string()
        } else {
            join_closers(&inner)
        };
        let inner_noun = if inner.len() <= 1 { "block" } else { "blocks" };
        let inner_clause = if nested {
            format!("close the inner open {inner_noun} with {inner_closers}, then ")
        } else {
            String::new()
        };
        let illegal = self.function_main_has_parameters || self.function_main_has_return_type;
        if illegal {
            return format!(
                "remove the value and write `return;`, {}, and close the remaining open blocks with {}; `main` takes no parameters and declares no return type.",
                self.illegal_main_phrase(),
                self.eof_help_closers()
            );
        }
        if self.function_is_main || !self.function_returns_value {
            // A unit or `main` return cannot carry a value at all: retaining
            // it would fail with E1101 for a literal or E1111 for `print`,
            // so only the removal is valid.
            return format!(
                "remove the value and write `return;`, and close the remaining open blocks with {closers}.",
                closers = self.eof_help_closers(),
            );
        }
        let fits = match (self.static_type(value), self.function_return_type) {
            (Some(HType::Int), Some(Type::Int)) => true,
            (Some(HType::Bool), Some(Type::Bool)) => true,
            (Some(HType::Int) | Some(HType::Bool) | Some(HType::Unit), _) => false,
            // A string literal is not a value: the return operand must be a
            // value of the declared type, so it calls for a replacement.
            (None, _) if matches!(value_kind(value), ExprKind::Str(_)) => false,
            _ => true,
        };
        if !fits {
            if nested {
                return format!(
                    "replace the returned value with a value of type `{declared}` (such as `{sample}`), write `;` after `return`, {inner_clause}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                );
            }
            return format!(
                "replace the returned value with a value of type `{declared}` (such as `{sample}`), write `;` after `return`, and close the remaining open blocks with {closers}.",
                closers = self.eof_help_closers()
            );
        }
        if nested {
            // A `return` inside a conditional or loop branch does not end
            // every path: the function still owes a tail value before its
            // own closing brace.
            return format!(
                "write `;` at the end of the file after `return`, {inner_clause}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
            );
        }
        format!(
            "write `;` at the end of the file after `return`, and close the remaining open blocks with {closers}.",
            closers = self.eof_help_closers()
        )
    }

    /// At end of file after a condition whose type is `Int`, name the
    /// `Bool` condition and the owed block, with the tail and illegal `main`
    /// completion the shared helper adds.
    pub(in crate::parser) fn eof_condition_help(&self, cond: &Expr) -> Option<Diagnostic> {
        let suffix = match self.static_type(cond) {
            Some(HType::Int) => {
                "replace the condition with a `Bool` comparison such as `0 < 1`".to_string()
            }
            Some(HType::Unit) => match inner_kind(cond) {
                ExprKind::Print { .. } => {
                    "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`"
                        .to_string()
                }
                ExprKind::Call { .. } => {
                    "write `;` and move the call before the condition as a statement, then replace the condition with a `Bool` comparison such as `0 < 1`"
                        .to_string()
                }
                _ => return None,
            },
            _ => return None,
        };
        let help = self.eof_help(
            Expected::plain("`{` to start a block"),
            &suffix,
            &[Closer::Block],
        );
        Some(Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `{` to start a block, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        ))
    }

    /// The help for a value tail at end of file in a function body.
    ///
    /// The edit is complete: the required value goes before the function's
    /// last closing brace, and every closer is counted per alternative. The
    /// expression is inspected through parentheses so a grouped `print` or
    /// call is classified like the ungrouped form, and a grouped expression
    /// that is terminated as a statement says to remove the parentheses
    /// first.
    pub(in crate::parser) fn eof_value_tail_help(&self, expr: &Expr) -> String {
        let (declared, sample) = self.declared_tail_names();
        // A `main` that declared parameters or a return type cannot be
        // completed into a legal program at all: name the removal.
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return "remove the illegal parts of the `main` signature at the end of the file and write `fn main() { }`; `main` takes no parameters and declares no return type."
                .to_string();
        }
        let mut inner = expr;
        let mut grouped = false;
        while let ExprKind::Paren(next) = &inner.kind {
            grouped = true;
            inner = next;
        }
        let is_print = matches!(inner.kind, ExprKind::Print { .. });
        let is_call = matches!(inner.kind, ExprKind::Call { .. });
        if self.function_block_depth > 1 {
            return self.value_tail_nested_help(inner, declared, sample);
        }
        if self.function_is_main {
            return self.value_tail_main_help(inner, grouped, is_print, is_call);
        }
        if self.function_returns_value {
            return self
                .value_tail_return_help(inner, grouped, is_print, is_call, declared, sample);
        }
        self.value_tail_unit_help(inner, grouped, is_print, is_call)
    }

    /// Under the M2 edition a value-returning call completed as a statement
    /// tail is rejected by the discard rule (RFC 0007 REQ-002), so the
    /// completion names printing or binding its result instead. Returns the
    /// call's name and its return type's source spelling when that applies.
    pub(super) fn m2_value_call_ending_as_statement(
        &self,
        inner: &Expr,
    ) -> Option<(String, &'static str)> {
        if self.edition != Edition::M2 {
            return None;
        }
        let ExprKind::Call { name, .. } = &inner.kind else {
            return None;
        };
        let sig = self.declared.get(name)?;
        let returns = sig.returns?;
        let ty = returns.name();
        Some((name.clone(), ty))
    }

    /// The value-tail help for an expression in a block nested inside the
    /// function body, where the block's value is discarded.
    pub(super) fn value_tail_nested_help(
        &self,
        inner: &Expr,
        declared: &str,
        sample: &str,
    ) -> String {
        let inner_blocks = self.function_block_depth as usize - 1;
        // Under M2 the nested block's discarded tail rejects a value-returning
        // call, so printing its result is named before the block closes.
        if let Some((name, ty)) = self.m2_value_call_ending_as_statement(inner) {
            if self.function_returns_value {
                let inner_text = if inner_blocks == 1 {
                    "close the inner block with `}`, then ".to_string()
                } else {
                    format!(
                        "close {inner_blocks} inner blocks with {}, then ",
                        close_braces(inner_blocks)
                    )
                };
                return format!(
                    "print the call's `{ty}` result in a statement `print({name}(...));` inside the nested block, then {inner_text}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                );
            }
            return format!(
                "print the call's `{ty}` result in a statement `print({name}(...));` inside the nested block, then close the inner block{} and the function body with {}; the M2 edition does not allow the result to be discarded.",
                if inner_blocks > 1 { "s" } else { "" },
                close_braces(inner_blocks + 1)
            );
        }
        if self.function_returns_value {
            let inner_text = if inner_blocks == 1 {
                "close the inner block with `}`, then ".to_string()
            } else {
                format!(
                    "close {inner_blocks} inner blocks with {}, then ",
                    close_braces(inner_blocks)
                )
            };
            if matches!(inner.kind, ExprKind::Str(_)) {
                return format!(
                    "print the text with `print(\"...\");` inside the nested block, then {inner_text}give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                );
            }
            return format!(
                "{inner_text}give the function a tail value of type `{declared}` (such as `{sample}`), then close the function body with `}}`."
            );
        }
        if matches!(inner.kind, ExprKind::Str(_)) {
            return format!(
                "print the text with `print(\"...\");` inside the nested block, then close the inner block{} and the function body with {}.",
                if inner_blocks > 1 { "s" } else { "" },
                close_braces(inner_blocks + 1)
            );
        }
        format!(
            "close the inner block{} and the function body with {}; the nested block discards its value.",
            if inner_blocks > 1 { "s" } else { "" },
            close_braces(inner_blocks + 1)
        )
    }

    /// The value-tail help for an expression in `main`, which returns no
    /// value.
    pub(super) fn value_tail_main_help(
        &self,
        inner: &Expr,
        grouped: bool,
        is_print: bool,
        is_call: bool,
    ) -> String {
        // Under M2 a value-returning call cannot become a statement whose
        // result is discarded, so the tail keeps the call but prints it.
        if is_call && let Some((name, ty)) = self.m2_value_call_ending_as_statement(inner) {
            if grouped {
                return format!(
                    "remove the parentheses around the call, print its `{ty}` result with `print({name}(...))` and close the block with `}}`; `main` has no return type and the M2 edition does not allow the result to be discarded."
                );
            }
            return format!(
                "print the call's `{ty}` result with `print({name}(...))` and close the block with `}}`; `main` has no return type and the M2 edition does not allow the result to be discarded."
            );
        }
        // A grouped `print` or call is a valid unit tail, but terminating
        // it as a statement means removing the parentheses first: a
        // parenthesised call is not a statement.
        if grouped {
            if is_print {
                return "remove the parentheses around the `print(...)`, write `;` after the `print(...)` and close the block with `}`; `main` has no return type."
                    .to_string();
            }
            if is_call {
                return "remove the parentheses around the call, write `;` after the call and close the block with `}`; `main` has no return type."
                    .to_string();
            }
            return "remove the parentheses, write `print(...);` for the value and close the block with `}`; `main` has no return type."
                .to_string();
        }
        if is_print {
            return "write `;` after the `print(...)` and close the block with `}`; `main` has no return type."
                .to_string();
        }
        if is_call {
            return "write `;` after the call and close the block with `}`; `main` has no return type."
                .to_string();
        }
        "write `print(...);` for the value and close the block with `}`; `main` has no return type."
            .to_string()
    }

    /// The value-tail help for an expression in a function that declares a
    /// return type.
    pub(super) fn value_tail_return_help(
        &self,
        inner: &Expr,
        grouped: bool,
        is_print: bool,
        is_call: bool,
        declared: &str,
        sample: &str,
    ) -> String {
        // The value is the function's tail when its type matches; a
        // mismatched literal needs a replacement of that type, and a call
        // needs either its value as the tail or a statement plus a tail
        // value.
        if is_call {
            if let Some((name, ty)) = self.m2_value_call_ending_as_statement(inner) {
                let grouped_lead = if grouped {
                    "remove the parentheses around the call, "
                } else {
                    ""
                };
                return format!(
                    "write `}}` to use the call's value as the function's tail only if it has type `{declared}`, or {grouped_lead}print its `{ty}` result in a statement `print({name}(...));` and add a tail value of type `{declared}` (such as `{sample}`) before the closing `}}`, because the M2 edition does not allow the result to be discarded."
                );
            }
            if grouped {
                return format!(
                    "write `}}` to use the call's value as the function's tail only if it has type `{declared}`, or remove the parentheses around the call, write `;` after the call and add a tail value of type `{declared}` (such as `{sample}`) before the closing `}}`."
                );
            }
            return format!(
                "write `}}` to use the call's value as the function's tail only if it has type `{declared}`, or write `;` after the call and add a tail value of type `{declared}` (such as `{sample}`) before the closing `}}`."
            );
        }
        if is_print {
            if grouped {
                return format!(
                    "remove the parentheses around the `print(...)`, write `;` after the `print(...)`, then add a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                );
            }
            return format!(
                "write `;` after the `print(...)`, then add a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        let literal_matches = match (&inner.kind, self.function_return_type) {
            (ExprKind::Int(_), Some(Type::Int)) => Some(true),
            (ExprKind::Bool(_), Some(Type::Bool)) => Some(true),
            (ExprKind::Int(_), Some(Type::Bool)) | (ExprKind::Bool(_), Some(Type::Int)) => {
                Some(false)
            }
            _ => None,
        };
        if literal_matches == Some(true) {
            return "write `}` to use the value as the function's tail.".to_string();
        }
        if literal_matches == Some(false) {
            return format!(
                "replace the value with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
            );
        }
        format!(
            "use the value as the function's tail only if it has type `{declared}`, or replace it with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
        )
    }

    /// The value-tail help for an expression in a unit function.
    pub(super) fn value_tail_unit_help(
        &self,
        inner: &Expr,
        grouped: bool,
        is_print: bool,
        is_call: bool,
    ) -> String {
        // Under M2 a value-returning call tail cannot become a statement
        // whose result is discarded, so print its result instead.
        if is_call && let Some((name, ty)) = self.m2_value_call_ending_as_statement(inner) {
            if grouped {
                return format!(
                    "remove the parentheses around the call, print its `{ty}` result with `print({name}(...))` and close the block with `}}`; this function returns no value and the M2 edition does not allow the result to be discarded."
                );
            }
            return format!(
                "print the call's `{ty}` result with `print({name}(...))` and close the block with `}}`; this function returns no value and the M2 edition does not allow the result to be discarded."
            );
        }
        // A unit function tail with a value: discard the value and close the
        // block, or write `;` after a call.
        if grouped {
            if is_call {
                return "remove the parentheses around the call, write `;` after the call and close the block with `}`; this function returns no value."
                    .to_string();
            }
            if is_print {
                return "remove the parentheses around the `print(...)`, write `;` after the `print(...)` and close the block with `}`; this function returns no value."
                    .to_string();
            }
            return "remove the parentheses, replace the value with `print(...);`, and close the block with `}`; this function returns no value."
                .to_string();
        }
        if is_call {
            "write `;` after the call and close the block with `}`; this function returns no value."
                .to_string()
        } else if is_print {
            "write `;` after the `print(...)` and close the block with `}`; this function returns no value."
                .to_string()
        } else {
            "replace the value with `print(...);` and close the block with `}`; this function returns no value."
                .to_string()
        }
    }
}
