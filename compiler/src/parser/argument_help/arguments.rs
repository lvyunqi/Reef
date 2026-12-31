//! Argument-list end-of-file completion wording and outer-sentence assembly.
use super::*;

impl Parser<'_> {
    /// The end-of-file help for a unit callee's argument list cut off
    /// after `given` arguments in a single call frame: argument fixes, the
    /// remaining parameters and the move step when the call sits in a
    /// value position.
    pub(in crate::parser::argument_help) fn eof_unit_argument_list_help(
        &self,
        sig: &FunctionSig,
        given: usize,
    ) -> String {
        let mut parts = Vec::new();
        // A whole-expression replacement makes an argument
        // replacement moot, so it is skipped then.
        let replaces =
            self.replaces_enclosing_expression() || self.replaced_enclosing_call().is_some();
        if replaces {
            // no argument-level step
        } else if let Some((index, expected)) = self.mismatched_argument(given) {
            let (name, sample) = match expected {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            parts.push(format!(
                "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        } else if let Some((index, required)) = self.operand_mismatch_in_argument() {
            let required = self.argument_replacement_type(index, required);
            let (name, sample) = match required {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            parts.push(format!(
                "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        }
        let mut missing = Vec::new();
        for ty in &sig.params[given..] {
            missing.push(self.type_sample(*ty));
        }
        let args = if missing.is_empty() {
            String::new()
        } else {
            format!(
                "add `, {}` for the remaining parameter{}, ",
                missing.join(", "),
                if missing.len() > 1 { "s" } else { "" }
            )
        };
        let mismatch = if parts.is_empty() {
            String::new()
        } else {
            format!("{} then ", parts.join(", then "))
        };
        match self.unit_call_step(false) {
            Some(step) => {
                let step = step.sentence(args.is_empty());
                let suffix = format!("{mismatch}{args}{step}");
                self.eof_help(Expected::naming("`)`", NamedCloser::Paren), &suffix, &[])
            }
            None => self.eof_help(
                Expected::naming("`)`", NamedCloser::Paren),
                &format!("{mismatch}{args}add `)` to close the argument list"),
                &[],
            ),
        }
    }

    /// Completion for a unit callee feeding another call argument list: the call
    /// moves to a statement before the enclosing call and the slot takes its value.
    pub(in crate::parser::argument_help) fn unit_callee_argument_list_help(
        &self,
        sig: &FunctionSig,
        given: usize,
    ) -> String {
        // A unit call feeding another call's argument cannot
        // stay a value: it moves to a statement before the
        // enclosing call, which then takes a value of its
        // parameter type. Extra or wrongly typed arguments are
        // corrected first, as the trailing-comma path names them.
        let mut parts: Vec<String> = Vec::new();
        let replaces =
            self.replaces_enclosing_expression() || self.replaced_enclosing_call().is_some();
        if given > sig.params.len() {
            let extra = given - sig.params.len();
            if extra == 1 {
                parts.push("remove the extra argument".to_string());
            } else {
                parts.push(format!("remove the {extra} extra arguments"));
            }
        }
        if !replaces {
            if let Some((index, expected)) = self.mismatched_argument(given) {
                let (name, sample) = match expected {
                    HType::Bool => ("Bool", "false"),
                    _ => ("Int", "0"),
                };
                parts.push(format!(
                    "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                    index + 1
                ));
            } else if let Some((index, required)) = self.operand_mismatch_in_argument() {
                let required = self.argument_replacement_type(index, required);
                let (name, sample) = match required {
                    HType::Bool => ("Bool", "false"),
                    _ => ("Int", "0"),
                };
                parts.push(format!(
                    "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                    index + 1
                ));
            }
        }
        let mut missing = Vec::new();
        for ty in sig.params.iter().skip(given) {
            missing.push(self.type_sample(*ty));
        }
        let close = if missing.is_empty() {
            "add `)`".to_string()
        } else {
            format!(
                "add `, {}` for the remaining parameter{} and `)`",
                missing.join(", "),
                if missing.len() > 1 { "s" } else { "" }
            )
        };
        parts.push(format!(
            "{close} to close the call, write `;` after it, move the call before the enclosing call, and {}",
            self.enclosing_slot_value()
        ));
        let suffix = parts.join(", then ");
        self.eof_help_with_outer(Expected::naming("`)`", NamedCloser::Paren), &suffix, false)
    }

    /// Completion for a declared callee past its parameter count: drop the extra
    /// argument and add the move step when the call sits in a value position.
    pub(in crate::parser::argument_help) fn overfull_argument_list_help(
        &self,
        sig: &FunctionSig,
    ) -> String {
        let mut base =
            "remove the extra argument and add `)` to close the argument list".to_string();
        // A unit callee in a value position still needs the move
        // to a statement and the value that position owes, as the
        // trailing-comma path names it.
        let mut base_names_replacement = false;
        if sig.returns.is_none()
            && self.calls.len() == 1
            && self.condition_base().is_none()
            && let Some(step) = self.unit_call_step(false)
        {
            base.push_str(", ");
            base.push_str(step.remainder());
            base_names_replacement = step.names_replacement;
        }
        self.eof_help_with_outer(
            Expected::naming("`)`", NamedCloser::Paren),
            &base,
            base_names_replacement,
        )
    }

    /// Completion for a declared callee with a missing or wrong argument: argument
    /// fixes, remaining parameters and the move step when the call sits in a value
    /// position.
    pub(in crate::parser::argument_help) fn declared_argument_list_help(
        &self,
        sig: &FunctionSig,
        given: usize,
    ) -> String {
        let mut parts = Vec::new();
        // A whole-expression replacement makes an argument
        // replacement moot, so it is skipped then.
        let replaces =
            self.replaces_enclosing_expression() || self.replaced_enclosing_call().is_some();
        if replaces {
            // no argument-level step
        } else if let Some((index, expected)) = self.mismatched_argument(given) {
            let (name, sample) = match expected {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            parts.push(format!(
                "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        } else if let Some((index, required)) = self.operand_mismatch_in_argument() {
            let required = self.argument_replacement_type(index, required);
            let (name, sample) = match required {
                HType::Bool => ("Bool", "false"),
                _ => ("Int", "0"),
            };
            parts.push(format!(
                "replace argument {} with a value of type `{name}` (such as `{sample}`)",
                index + 1
            ));
        }
        if given < sig.params.len() {
            let mut missing = Vec::new();
            for ty in &sig.params[given..] {
                missing.push(self.type_sample(*ty));
            }
            parts.push(format!(
                "add `, {}` for the remaining parameter{} and `)` to close the argument list",
                missing.join(", "),
                if missing.len() > 1 { "s" } else { "" }
            ));
        } else {
            parts.push("add `)` to close the argument list".to_string());
        }
        let base = parts.join(", then ");
        self.eof_help_with_outer(Expected::naming("`)`", NamedCloser::Paren), &base, false)
    }

    /// `eof_help_with_outer` together with the append action its sentence
    /// describes, when the completion is a plain closing-delimiter append and
    /// no step clause was added: a named closer the suffix itself writes, plus
    /// only owed closing delimiters. Any step (a comparison, a move to a
    /// statement, a replacement, a condition fix) makes the append alone
    /// insufficient, so the action is dropped then.
    pub(in crate::parser::argument_help) fn eof_help_with_outer_repair(
        &self,
        what: Expected,
        suffix: &str,
        suffix_names_replacement: bool,
    ) -> (String, Option<RepairAction>) {
        let (local_step, condition_step) = self.condition_steps();
        let local_step = self.enclosing_local_step(local_step);
        let local_moves = moves_call(local_step);
        let (tail, named_parens, tail_terminal, tail_names_replacement) =
            self.enclosing_argument_tail();
        let tail = if local_moves { String::new() } else { tail };
        let inner_names_replacement =
            suffix_names_replacement || (!local_moves && tail_names_replacement);
        // An enclosing operator whose result cannot satisfy the position
        // around it names the replacement: a comparison in an `Int` slot or
        // an arithmetic expression in a `Bool` slot. Inside a condition the
        // condition step already names that edit, so it is added only
        // outside one. Replacing the whole enclosing operator expression
        // makes an inner step that only fixes that expression moot: the
        // argument replacement, comparison or call replacement is dropped,
        // unless an inner step already names the whole-expression replacement.
        let operator_replacement = if self.condition_base().is_none() && !inner_names_replacement {
            self.enclosing_result_replacement()
        } else {
            None
        };
        let local = if operator_replacement.is_some() {
            String::new()
        } else {
            local_step
                .map(|step| format!(", {}", step.text))
                .unwrap_or_default()
        };
        let operator = operator_replacement
            .as_ref()
            .map(|(replacement, _)| format!(", then {replacement}"))
            .unwrap_or_default();
        // Replacing the whole enclosing expression drops the parenthesised
        // groups it opened, so those closers leave the owed list.
        let operator_parens = operator_replacement
            .as_ref()
            .map(|(_, parens)| *parens)
            .unwrap_or(0);
        if local_moves || tail_terminal {
            // A moved call leaves the condition to be replaced, so the
            // frames further out are discarded with it: only the closers
            // outside the condition (and the condition block itself) stay
            // owed, and no condition-level step follows.
            if let Some(block) = self.condition_base() {
                return (
                    self.eof_help_for(
                        &self.open_closers[..block],
                        what,
                        &format!("{suffix}{local}{tail}"),
                        &[Closer::Block],
                    ),
                    None,
                );
            }
        }
        // A move anywhere in the chain replaces the condition, so no
        // condition-level step follows it.
        let condition = if local_moves || tail_terminal {
            String::new()
        } else {
            condition_step
                .map(|step| format!(", {}", step.text))
                .unwrap_or_default()
        };
        let (sentence, accounted_parens, steps_empty) = self.outer_sentence(
            suffix,
            &local,
            &tail,
            &operator,
            &condition,
            named_parens,
            operator_parens,
        );
        let (text, repair) = self.eof_help_for_accounted_repair(
            &self.open_closers,
            what,
            &sentence,
            &[],
            accounted_parens,
        );
        let appends_to_a_statement = steps_empty && self.append_completes_statement();
        (text, if appends_to_a_statement { repair } else { None })
    }

    fn outer_sentence(
        &self,
        suffix: &str,
        local: &str,
        tail: &str,
        operator: &str,
        condition: &str,
        named_parens: usize,
        operator_parens: usize,
    ) -> (String, usize, bool) {
        let discard =
            if local.is_empty() && tail.is_empty() && operator.is_empty() && condition.is_empty() {
                self.m2_discarded_statement_step()
                    .map(|step| format!(", {step}"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
        let steps_empty = local.is_empty()
            && tail.is_empty()
            && operator.is_empty()
            && condition.is_empty()
            && discard.is_empty();
        if tail.is_empty() {
            (
                format!("{suffix}{local}{operator}{condition}{discard}"),
                operator_parens,
                steps_empty,
            )
        } else {
            (
                format!("{suffix}{local}{tail}{operator}{condition}{discard}"),
                named_parens + operator_parens,
                steps_empty,
            )
        }
    }

    /// The extra step the M2 edition needs when a call whose result is
    /// non-unit completes in a statement position: the M2 discard rule
    /// (RFC 0007 REQ-002) rejects the implicit discard, so the completion must
    /// name printing or binding the result and must not record a mechanical
    /// append that alone would fail the checker.
    pub(in crate::parser::argument_help) fn m2_discarded_statement_step(&self) -> Option<String> {
        if self.edition != Edition::M2 || self.condition_base().is_some() {
            return None;
        }
        // A value-returning function's own tail is a value position, not a
        // discarded statement, even though a call starts like a statement.
        // A nested block inside such a function still discards its tail.
        if self.function_returns_value && !self.function_is_main && self.function_block_depth <= 1 {
            return None;
        }
        if self.calls.len() != 1 {
            return None;
        }
        let frame = self.calls.last()?;
        let sig = self.declared.get(&frame.callee)?;
        let returns = sig.returns?;
        let statement_like = frame
            .paren_index
            .checked_sub(1)
            .and_then(|below| self.open_closers.get(below))
            == Some(&Closer::Stmt);
        if !statement_like {
            return None;
        }
        let name = returns.name();
        Some(format!(
            "then print its `{name}` result in a statement `print({}(...));` or bind it with `let`, because the M2 edition does not allow the value to be discarded",
            frame.callee
        ))
    }

    /// Whether the completion's missing characters are the whole edit: the
    /// program declares exactly one legal `main` (the pre-scan counts one
    /// header and its signature carries no parameters or return type), the
    /// expression being completed is the statement-like one itself and no
    /// enclosing call frame or condition is open. With one call frame open
    /// that means the closer directly below its argument list is
    /// `Closer::Stmt` and its result fits the position around it; with no
    /// call frame (`print` cut off before its `(`) the marker is on top of
    /// the open-closer stack. Every other shape needs an edit beyond closing
    /// delimiters: a program with no `main`, two declarations of it, or one
    /// with parameters or a return type (checks E1003/E1006 before any body),
    /// a unit-valued call initializing a `let`, feeding another call's
    /// argument, standing in a condition, or sitting in a value-returning
    /// function's tail is still rejected after the closers are appended.
    pub(in crate::parser::argument_help) fn append_completes_statement(&self) -> bool {
        if !self.program_declares_legal_main() {
            return false;
        }
        if self.condition_base().is_some() {
            return false;
        }
        if self.calls.is_empty() {
            return self.open_closers.last() == Some(&Closer::Stmt);
        }
        if self.calls.len() != 1 {
            return false;
        }
        let frame = &self.calls[0];
        if !matches!(CallStep::of(frame), CallStep::Fits) {
            return false;
        }
        frame
            .paren_index
            .checked_sub(1)
            .and_then(|below| self.open_closers.get(below))
            == Some(&Closer::Stmt)
    }
}
