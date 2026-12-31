//! End-of-file help for parenthesised groups and condition groups.
use super::*;

impl Parser<'_> {
    /// The help for a condition cut off at end of file while a group inside
    /// it is still open: replace the whole condition with a `Bool` comparison
    /// and write the block, counting only the closers outside the condition.
    pub(in crate::parser) fn eof_condition_in_group_help(&self, block: usize) -> String {
        self.eof_help_for(
            &self.open_closers[..block],
            Expected::plain("`{` to start a block"),
            "replace the condition with a `Bool` comparison such as `0 < 1`",
            &[Closer::Block],
        )
    }

    /// Help for an unfinished parenthesised expression at end of file when it
    /// is the block's own value.
    ///
    /// An enclosing operator or call slot decides whether the value inside
    /// the parentheses fits before the group closes, so the replacement of
    /// a mismatched literal is named first.
    pub(in crate::parser) fn eof_grouped_value_help(&self, inner: &Expr) -> String {
        let (tail, names_replacement) = self.eof_grouped_value_tail(inner);
        // The tail already names the inner replacement when the literal or
        // unit call does not fit the declared return type, so the prefix is
        // only added when it does not.
        if names_replacement {
            return tail;
        }
        match self.group_inner_replacement(inner) {
            Some(prefix) => prefixed_sentence(&prefix, &tail),
            None => tail,
        }
    }

    pub(in crate::parser) fn eof_grouped_value_tail(&self, inner: &Expr) -> (String, bool) {
        let (declared, sample) = self.declared_tail_names();
        let close = self.close_parens_phrase();
        let inner_type = self.static_type(inner);
        let inner_is_str = matches!(inner_kind(inner), ExprKind::Str(_));
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return (
                format!(
                    "replace the unfinished parenthesised expression with `print(...);`, {}, and close the block with `}}`; `main` takes no parameters and declares no return type.",
                    self.illegal_main_phrase()
                ),
                true,
            );
        }
        // An enclosing operator decides the whole expression's type; closing
        // the group is the right completion there, not rewriting the literal
        // inside it. Without one, a group that is a call
        // argument produces the callee's return type.
        let overall_result = self
            .enclosing_results
            .first()
            .map(|enclosing| enclosing.result)
            .or_else(|| self.calls.iter().rev().find_map(|frame| frame.result));
        if let Some(overall) = overall_result {
            return self.eof_grouped_overall_tail(overall, &close, declared, sample);
        }
        self.eof_grouped_inner_tail(inner_type, inner_is_str, &close, declared, sample)
    }

    /// The grouped-value completion when an enclosing operator or call
    /// decides the whole expression's type: a unit tail moves the group to a
    /// print statement, and a value tail closes or replaces the expression to
    /// match the declared return type.
    pub(super) fn eof_grouped_overall_tail(
        &self,
        overall: HType,
        close: &str,
        declared: &str,
        sample: &str,
    ) -> (String, bool) {
        if self.function_is_main || !self.function_returns_value {
            let tail = if self.function_is_main {
                "`main` has no return type"
            } else {
                "this function returns no value"
            };
            return (
                format!(
                    "{close}, print the expression with `print(...);` in a statement, and close the block with `}}`; {tail}."
                ),
                false,
            );
        }
        let matches = match (overall, self.function_return_type) {
            (HType::Int, Some(Type::Int)) => Some(true),
            (HType::Bool, Some(Type::Bool)) => Some(true),
            (HType::Int, Some(Type::Bool)) | (HType::Bool, Some(Type::Int)) => Some(false),
            _ => None,
        };
        match matches {
            Some(true) => (
                format!(
                    "{close} and close the block with `}}` to use the value as the function's tail."
                ),
                false,
            ),
            Some(false) => (
                format!(
                    "{close} and replace the expression with a value of type `{declared}` (such as `{sample}`), then close the block with `}}`."
                ),
                false,
            ),
            None => (
                format!(
                    "{close} and close the block with `}}` only if the expression has type `{declared}`, or replace it with an expression of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                ),
                false,
            ),
        }
    }

    /// The grouped-value completion without an enclosing operator or call
    /// result: a unit, main or print inner value moves to a statement, and a
    /// value inner tail closes or is replaced to match the declared return
    /// type.
    pub(super) fn eof_grouped_inner_tail(
        &self,
        inner_type: Option<HType>,
        inner_is_str: bool,
        close: &str,
        declared: &str,
        sample: &str,
    ) -> (String, bool) {
        if self.function_is_main || !self.function_returns_value {
            let tail = if self.function_is_main {
                "`main` has no return type"
            } else {
                "this function returns no value"
            };
            if matches!(inner_type, Some(HType::Unit)) {
                return (
                    format!("{close} and close the block with `}}`; {tail}."),
                    false,
                );
            }
            if inner_is_str {
                return (
                    format!(
                        "replace the unfinished parenthesised expression with `print(\"...\");` and close the block with `}}`; {tail}."
                    ),
                    true,
                );
            }
            return (
                format!(
                    "replace the unfinished parenthesised expression with `print(...);` and close the block with `}}`; {tail}."
                ),
                true,
            );
        }
        if inner_is_str {
            return (
                format!(
                    "replace the unfinished parenthesised expression with `print(\"...\");`, then write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                ),
                true,
            );
        }
        if matches!(inner_type, Some(HType::Unit)) {
            return (
                format!(
                    "replace the unfinished parenthesised expression with `print(...);`, then write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`."
                ),
                true,
            );
        }
        let matches = match (inner_type, self.function_return_type) {
            (Some(HType::Int), Some(Type::Int)) => Some(true),
            (Some(HType::Bool), Some(Type::Bool)) => Some(true),
            (Some(HType::Int), Some(Type::Bool)) | (Some(HType::Bool), Some(Type::Int)) => {
                Some(false)
            }
            _ => None,
        };
        match matches {
            Some(true) => (
                format!(
                    "{close} and close the block with `}}` to use the value as the function's tail."
                ),
                false,
            ),
            Some(false) => (
                format!(
                    "replace the value inside the parentheses with an expression of type `{declared}` (such as `{sample}`), {close}, and close the block with `}}`."
                ),
                true,
            ),
            None => (format!("{close} and close the block with `}}`."), false),
        }
    }

    /// Help for an unfinished parenthesised expression at end of file inside a
    /// nested block; a mismatched inner
    /// value under an enclosing operator or call slot is replaced first.
    pub(in crate::parser) fn eof_grouped_nested_help(&self, inner: &Expr) -> String {
        let (tail, names_replacement) = self.eof_grouped_nested_tail(inner);
        if names_replacement {
            return tail;
        }
        match self.group_inner_replacement(inner) {
            Some(prefix) => prefixed_sentence(&prefix, &tail),
            None => tail,
        }
    }

    pub(in crate::parser) fn eof_grouped_nested_tail(&self, inner: &Expr) -> (String, bool) {
        let (declared, sample) = self.declared_tail_names();
        let close = self.close_parens_phrase();
        let inner_blocks = self.function_block_depth.saturating_sub(1) as usize;
        let inner_text = if inner_blocks <= 1 {
            "close the inner block with `}`".to_string()
        } else {
            format!(
                "close {inner_blocks} inner blocks with {}",
                close_braces(inner_blocks)
            )
        };
        let inner_is_str = matches!(inner_kind(inner), ExprKind::Str(_));
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return (
                format!(
                    "{close}, {inner_text}, {}, and close the function body with `}}`; `main` takes no parameters and declares no return type.",
                    self.illegal_main_phrase()
                ),
                false,
            );
        }
        if self.function_returns_value {
            if inner_is_str {
                return (
                    format!(
                        "replace the unfinished parenthesised expression with `print(\"...\");`, then {inner_text}, then give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                    ),
                    true,
                );
            }
            return (
                format!(
                    "{close}, then {inner_text}, then give the function a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                ),
                false,
            );
        }
        if inner_is_str {
            return (
                format!(
                    "replace the unfinished parenthesised expression with `print(\"...\");`, then close the inner block{} and the function body with {}; the nested block discards its value.",
                    if inner_blocks > 1 { "s" } else { "" },
                    close_braces(inner_blocks + 1)
                ),
                true,
            );
        }
        (
            format!(
                "{close}, then close the inner block{} and the function body with {}; the nested block discards its value.",
                if inner_blocks > 1 { "s" } else { "" },
                close_braces(inner_blocks + 1)
            ),
            false,
        )
    }

    /// Chooses the end-of-file help for an unfinished group by the position
    /// it sits in. When the position itself needs no replacement, a group
    /// inside a call's argument still names the enclosing calls' groups,
    /// remaining parameters and closers.
    pub(in crate::parser) fn eof_group_end_help(&self, inner: &Expr) -> String {
        let help = self.eof_group_end_help_for_position(inner);
        if help.is_empty()
            && let Some(help) = self.eof_group_in_call_help()
        {
            return help;
        }
        help
    }

    /// The end-of-file help for an unfinished group decided by the position
    /// around it: a condition, a `return` value, a function or block tail,
    /// or a call slot that needs its inner value replaced.
    pub(super) fn eof_group_end_help_for_position(&self, inner: &Expr) -> String {
        if let Some(block) = self.condition_base() {
            return self.eof_group_end_in_condition(block, inner);
        }
        // A group that is the value of `return` names what the declared
        // return type still needs; a unit or `main` return cannot carry a
        // value at all, so only removing it is offered.
        if let Some(return_index) = self
            .open_closers
            .iter()
            .rposition(|closer| *closer == Closer::ReturnValue)
        {
            return self.eof_group_end_in_return(return_index, inner);
        }
        if self.in_top_level_tail() {
            return self.eof_grouped_value_help(inner);
        }
        if self.function_block_depth > 1 && self.open_closers.contains(&Closer::TailExpr) {
            return self.eof_grouped_nested_help(inner);
        }
        // A group inside a call argument or a statement candidate is not a
        // value tail, but its inner literal may still fail the enclosing
        // slot or operand, so the replacement is named before closing
        // When an enclosing operator's result itself
        // conflicts with the position around it, the whole expression is
        // replaced instead.
        self.eof_group_end_replacement(inner)
    }

    /// The end-of-file help for an unfinished group that is a condition: the
    /// condition's own result type decides whether the condition is replaced
    /// or a mismatched literal inside the group is replaced instead.
    pub(super) fn eof_group_end_in_condition(&self, block: usize, inner: &Expr) -> String {
        // The condition's own result type decides whether the condition
        // must be replaced; when that result is already `Bool`, a
        // mismatched literal inside the group is replaced instead of
        // rewriting the whole condition.
        let condition_type = self
            .enclosing_results
            .first()
            .map(|enclosing| enclosing.result)
            .or_else(|| self.static_type(inner));
        if !matches!(condition_type, Some(HType::Bool)) {
            return self.eof_condition_in_group_help(block);
        }
        // A condition that is already `Bool` can still hold a nested
        // operator whose result does not fit its operand position, such
        // as the equality in `if 1 < (2 == (3`.
        if let Some((replacement, parens)) = self.enclosing_result_replacement() {
            return self.eof_replace_expression_help(&replacement, parens);
        }
        self.group_replacement_help(inner).unwrap_or_default()
    }

    /// The end-of-file help for an unfinished group that is a `return`
    /// value: a unit or `main` return only removes the value, and a value
    /// return replaces the whole expression or the group's inner literal.
    pub(super) fn eof_group_end_in_return(&self, return_index: usize, inner: &Expr) -> String {
        if !self.function_returns_value || self.function_is_main {
            // Removing the whole value also drops the parentheses it
            // opened: the completion only adds `return;` and the block
            // closers outside the value.
            let outside = &self.open_closers[..return_index];
            return self.eof_help_for(
                outside,
                Expected::plain(""),
                "remove the value and write `return;`",
                &[],
            );
        }
        if let Some((replacement, parens)) = self.enclosing_result_replacement() {
            return self.eof_replace_expression_help(&replacement, parens);
        }
        self.group_replacement_help(inner).unwrap_or_default()
    }

    /// The end-of-file help for an unfinished group in a call argument or a
    /// statement candidate: an enclosing operator's result conflict replaces
    /// the whole expression, and otherwise a bad inner literal is replaced
    /// before the group closes.
    pub(super) fn eof_group_end_replacement(&self, inner: &Expr) -> String {
        if let Some((replacement, parens)) = self.enclosing_result_replacement() {
            return self.eof_replace_expression_help(&replacement, parens);
        }
        self.group_replacement_help(inner).unwrap_or_default()
    }

    /// The end-of-file help for a group whose inner literal is replaced:
    /// the replacement prefix moved before the group sentence's first letter,
    /// or `None` when the inner literal fits.
    pub(super) fn group_replacement_help(&self, inner: &Expr) -> Option<String> {
        let prefix = self.group_inner_replacement(inner)?;
        let base = self
            .eof_group_replacement_help("write `)` to close the parenthesised expression")
            .unwrap_or_else(|| {
                self.eof_help(
                    Expected::naming(
                        "`)` to close the parenthesised expression",
                        NamedCloser::Paren,
                    ),
                    "write `)` to close the parenthesised expression",
                    &[],
                )
            });
        Some(prefixed_sentence(&prefix, &base))
    }
}
