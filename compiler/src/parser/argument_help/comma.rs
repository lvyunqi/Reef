//! Trailing-comma end-of-file completion help for open argument lists.
//! Split out of `argument_help.rs` to keep argument-list completion modules
//! focused and below the source size ratchet.

use super::*;

/// Which statement-move steps a trailing-comma completion applied.
#[derive(Clone, Copy)]
struct TrailingCommaMoves {
    pub(super) condition_is_print: bool,
    pub(super) nested_print: bool,
    pub(super) value_print: bool,
    pub(super) nested_unit: bool,
    /// Whether the appended steps already name replacing the whole enclosing
    /// expression with a value.
    pub(super) names_replacement: bool,
}
/// The chain steps one trailing-comma completion reads after its argument
/// and move fixes.
struct TrailingChain {
    pub(super) local_step: Option<StepClause>,
    pub(super) condition_step: Option<StepClause>,
    pub(super) tail: String,
    pub(super) outer_named: usize,
    pub(super) tail_terminal: bool,
    pub(super) operator_replacement: Option<(String, usize)>,
}

impl Parser<'_> {
    /// Adds the argument fixes a trailing comma's end-of-file completion
    /// names (a mismatched or operator-mismatched argument and extra
    /// arguments) to `suffix`; the operator-mismatch step records the argument
    /// it already named so a second replacement is not added.
    fn eof_trailing_comma_argument_steps(
        &self,
        is_print: bool,
        sig: &Option<FunctionSig>,
        args_len: usize,
        suffix: &mut String,
    ) {
        // An operator operand inside the last argument that
        // differs from the operator's operand type still needs
        // its replacement before the list closes. A whole
        // enclosing expression or call frame replacement makes
        // the argument fixes moot, so they are skipped then.
        let replaces =
            self.replaces_enclosing_expression() || self.replaced_enclosing_call().is_some();
        let mut named_argument: Option<usize> = None;
        if !is_print
            && !replaces
            && let Some((index, required)) = self.operand_mismatch_in_argument()
        {
            let required = self.argument_replacement_type(index, required);
            let (name, sample) = match required {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            named_argument = Some(index);
            suffix.push_str(&format!(
                ", then replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        }
        // An argument list already past the declared arity
        // must lose the extra arguments too: removing only
        // the comma leaves E1103.
        if let Some(sig) = &sig
            && !is_print
            && args_len > sig.params.len()
        {
            let extra = args_len - sig.params.len();
            if extra == 1 {
                suffix.push_str(", then remove the extra argument");
            } else {
                suffix.push_str(&format!(", then remove the {extra} extra arguments"));
            }
        }
        if !is_print
            && !replaces
            && let Some((index, expected)) = self.mismatched_argument(args_len)
            && named_argument != Some(index)
        {
            let (name, sample) = match expected {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            suffix.push_str(&format!(
                ", then replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        }
    }

    /// The statement moves a trailing-comma completion needs: a nested `print`
    /// or unit call in an enclosing argument moves to a statement, and a `print`
    /// or unit call in a single-frame value position needs its move plus the
    /// value the position owes. Appends those steps to `suffix`; returns the
    /// flags the caller uses for its condition step and closer accounting.
    fn eof_trailing_comma_moves(
        &self,
        is_print: bool,
        sig: &Option<FunctionSig>,
        suffix: &mut String,
    ) -> TrailingCommaMoves {
        // A `print` inside another call's argument list cannot
        // stay a nested value: closing it needs the move to a
        // statement and a value of the enclosing parameter
        // type.
        let nested_print = is_print && self.calls.len() >= 2;
        if nested_print {
            let destination = if self.condition_base().is_some() {
                "condition"
            } else {
                "enclosing call"
            };
            suffix.push_str(&format!(
            ", add `)` to close the `print` call, move the `print(...)` statement before the {destination}, and "
        ));
            suffix.push_str(&self.enclosing_slot_value());
        }
        // Only a `print` that is itself the condition
        // expression requires replacing the condition; an
        // inner `print` feeding an outer `Bool` call does
        // not.
        let condition_is_print = is_print
            && self.condition_base().is_some()
            && self.calls.first().is_some_and(|f| f.callee == "print");
        if condition_is_print {
            suffix.push_str(
            ", write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
        );
        }
        // A `print` that is the whole initializer/return value
        // or assignment value (not a condition and not inside
        // an enclosing call) must still move to a statement
        // and leave a value for that position.
        let is_unit_call = !is_print && sig.as_ref().is_some_and(|s| s.returns.is_none());
        let value_print_step = if (is_print || is_unit_call)
            && !condition_is_print
            && self.condition_base().is_none()
            && self.calls.len() == 1
        {
            self.unit_call_step(is_print)
        } else {
            None
        };
        let mut names_replacement = false;
        if let Some(step) = &value_print_step {
            suffix.push_str(&format!(", {}", step.sentence(true)));
            names_replacement = step.names_replacement;
        }
        // A unit call feeding another call's argument cannot
        // stay a value: it closes, moves to a statement before
        // the enclosing call, and the enclosing slot takes a
        // value, as the non-trailing path names it.
        let nested_unit_step = if !is_print
            && self.calls.len() >= 2
            && self.condition_base().is_none()
            && sig.as_ref().is_some_and(|s| s.returns.is_none())
        {
            Some(format!(
                "add `)` to close the call, write `;` after it, move the call before the enclosing call, and {}",
                self.enclosing_slot_value()
            ))
        } else {
            None
        };
        if let Some(step) = &nested_unit_step {
            suffix.push_str(&format!(", then {step}"));
        }
        TrailingCommaMoves {
            condition_is_print,
            nested_print,
            value_print: value_print_step.is_some(),
            nested_unit: nested_unit_step.is_some(),
            names_replacement,
        }
    }

    /// The initial suffix and move facts of a trailing comma at end of file:
    /// whether the list still owes an argument or the comma goes, plus the
    /// argument and operator fixes.
    fn trailing_comma_suffix(&self, args_len: usize) -> (String, TrailingCommaMoves) {
        let callee = self.current_callee();
        let is_print = callee == Some("print");
        let sig = callee.and_then(|name| self.declared.get(name).cloned());
        let owes_argument = is_print || sig.as_ref().is_none_or(|s| args_len < s.params.len());
        let remaining = self.remaining_argument_samples(args_len);
        let mut suffix = if owes_argument {
            format!("write an argument after `,` (such as `{remaining}`)")
        } else {
            "remove the `,` after the last argument".to_string()
        };
        self.eof_trailing_comma_argument_steps(is_print, &sig, args_len, &mut suffix);
        let moves = self.eof_trailing_comma_moves(is_print, &sig, &mut suffix);
        (suffix, moves)
    }

    /// The chain steps a trailing comma completion needs after its argument
    /// and move fixes: the innermost call's step and condition step, the
    /// enclosing calls' tail, and any whole-expression replacement.
    fn trailing_comma_chain(&self, moves: &TrailingCommaMoves) -> TrailingChain {
        let (local_step, condition_step) = if moves.condition_is_print || moves.value_print {
            (None, None)
        } else {
            self.condition_steps()
        };
        // Outside a condition the innermost call's own position still
        // decides, as the non-trailing path does: an `Int` result in a
        // `Bool` slot is compared, a `Bool` result in an `Int` slot is
        // replaced.
        let local_step = local_step.or_else(|| self.innermost_call_step());
        // When an enclosing call frame is replaced as a whole, the innermost
        // call's own step repairs an expression that replacement discards,
        // so it is dropped.
        let local_step = if self.replaced_enclosing_call().is_some() {
            None
        } else {
            local_step
        };
        // A trailing comma closes the current call before naming the
        // enclosing calls' remaining parameters and the condition steps, so
        // the completion stays in the order the source must be written.
        let (tail, outer_named, tail_terminal, tail_names_replacement) =
            self.enclosing_argument_tail();
        // An enclosing operator whose result conflicts with the value
        // position around it names the replacement, as the non-trailing
        // path does. A step already in the suffix or the enclosing tail
        // that names the replacement (a unit call's move wording) already
        // covers it.
        let inner_names_replacement = moves.names_replacement || tail_names_replacement;
        let operator_replacement = if self.condition_base().is_none() && !inner_names_replacement {
            self.enclosing_result_replacement()
        } else {
            None
        };
        // Replacing the whole enclosing operator expression makes an inner
        // step that only fixes that expression moot, so it is dropped.
        let local_step = if operator_replacement.is_some() {
            None
        } else {
            local_step
        };
        TrailingChain {
            local_step,
            condition_step,
            tail,
            outer_named,
            tail_terminal,
            operator_replacement,
        }
    }

    /// The completion help for a trailing comma cut off at end of file:
    /// whether the list still owes an argument or the comma goes, the
    /// argument and operator fixes, the moves, and the closers still open.
    /// The caller closes the call's frame and reports the diagnostic.
    pub(in crate::parser) fn eof_trailing_comma_help(&self, args_len: usize) -> String {
        let (mut suffix, moves) = self.trailing_comma_suffix(args_len);
        let chain = self.trailing_comma_chain(&moves);
        let local_step = chain.local_step;
        let local = local_step
            .map(|step| format!(", {}", step.text))
            .unwrap_or_default();
        let operator = chain
            .operator_replacement
            .as_ref()
            .map(|(replacement, _)| format!(", then {replacement}"))
            .unwrap_or_default();
        let operator_parens = chain
            .operator_replacement
            .as_ref()
            .map(|(_, parens)| *parens)
            .unwrap_or(0);
        let condition = if moves_call(local_step) || chain.tail_terminal {
            String::new()
        } else {
            chain
                .condition_step
                .map(|step| format!(", {}", step.text))
                .unwrap_or_default()
        };
        let tail = if moves_call(local_step) {
            // The moved innermost call is part of the condition that gets
            // replaced, so the frames further out are discarded with it:
            // name nothing of theirs (the terminal branch below also leaves
            // their closers unowed).
            String::new()
        } else {
            chain.tail
        };
        let discard = if tail.is_empty()
            && local_step.is_none()
            && chain.condition_step.is_none()
            && operator.is_empty()
            && !moves.nested_print
            && !moves.value_print
            && !moves.nested_unit
        {
            self.m2_discarded_statement_step()
                .map(|step| format!(", {step}"))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let current_named = if moves.nested_print || moves.value_print || moves.nested_unit {
            // The move sentence above already names the `print` call's `)`:
            // one for a nested `print` and one for the value-position step.
            1
        } else if !tail.is_empty()
            || local_step.is_some()
            || chain.condition_step.is_some()
            || !operator.is_empty()
            || !discard.is_empty()
        {
            suffix.push_str(", add `)` to close the argument list");
            1
        } else {
            0
        };
        let suffix = format!("{suffix}{local}{tail}{operator}{condition}{discard}");
        if (moves_call(local_step) || chain.tail_terminal) && self.condition_base().is_some() {
            // The moved call replaces the condition, so the frames further
            // out are discarded with it: only the closers outside the
            // condition (and the condition block) stay owed.
            let block = self.condition_base().unwrap();
            self.eof_help_for(
                &self.open_closers[..block],
                Expected::plain("an expression"),
                &suffix,
                &[Closer::Block],
            )
        } else {
            self.eof_help_for_accounted(
                &self.open_closers,
                Expected::plain("an expression"),
                &suffix,
                &[],
                chain.outer_named + current_named + operator_parens,
            )
        }
    }
}
