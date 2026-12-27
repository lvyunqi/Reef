//! Argument list parsing for the parser.
//!
//! `arguments` parses one call's argument list and hands the end-of-file
//! completion to the helpers in `argument_help`.

use super::argument_help::{COMPARE_CALL_STEP, COMPARE_OPERAND_STEP, CallStep, MOVE_CALL_STEP};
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
            let help = self.eof_empty_argument_list_help(callee);
            let location = self.peek().location;
            self.calls.pop();
            self.open_closers.pop();
            return Err(Diagnostic::new(
                codes::E0201,
                location,
                "expected an expression, found end of file",
                "the grammar of Reef does not allow this token here.",
                help,
            ));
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
                        // A trailing comma still owes an argument: closing the
                        // list now would leave `f(1,)`, which the grammar
                        // rejects, so name the missing argument and the
                        // closers of what is still open.
                        // A trailing comma still owes an argument, unless
                        // the declared arity is already satisfied: then the
                        // comma itself is what must go. The condition and
                        // result type decide the rest of the edit, and the
                        // closer list keeps naming every delimiter still
                        // owed.
                        let callee = self.current_callee();
                        let is_print = callee == Some("print");
                        let sig = callee.and_then(|name| self.declared.get(name).cloned());
                        let owes_argument =
                            is_print || sig.as_ref().map_or(true, |s| args.len() < s.params.len());
                        let remaining = self.remaining_argument_samples(args.len());
                        let mut suffix = if owes_argument {
                            format!("write an argument after `,` (such as `{remaining}`)")
                        } else {
                            "remove the `,` after the last argument".to_string()
                        };
                        // An operator operand inside the last argument that
                        // differs from the operator's operand type still needs
                        // its replacement before the list closes. A whole
                        // enclosing expression or call frame replacement makes
                        // the argument fixes moot, so they are skipped then.
                        let replaces = self.replaces_enclosing_expression()
                            || self.replaced_enclosing_call().is_some();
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
                            && args.len() > sig.params.len()
                        {
                            let extra = args.len() - sig.params.len();
                            if extra == 1 {
                                suffix.push_str(", then remove the extra argument");
                            } else {
                                suffix.push_str(&format!(
                                    ", then remove the {extra} extra arguments"
                                ));
                            }
                        }
                        if !is_print
                            && !replaces
                            && let Some((index, expected)) = self.mismatched_argument(args.len())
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
                        let is_unit_call =
                            !is_print && sig.as_ref().is_some_and(|s| s.returns.is_none());
                        let value_print_step = if (is_print || is_unit_call)
                            && !condition_is_print
                            && self.condition_base().is_none()
                            && self.calls.len() == 1
                        {
                            self.unit_call_value_step(is_print).or_else(|| {
                                if self.in_return_value()
                                    && (!self.function_returns_value || self.function_is_main)
                                {
                                    let (noun, before) = if is_print {
                                        ("`print` call", "`print`")
                                    } else {
                                        ("call", "call")
                                    };
                                    Some(format!(
                                        "add `)` to close the {noun}, write `;` after it, move the {before} before the `return`, and write `return;` without a value"
                                    ))
                                } else {
                                    None
                                }
                            })
                        } else {
                            None
                        };
                        if let Some(step) = &value_print_step {
                            suffix.push_str(&format!(", {step}"));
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
                        let (local_step, condition_step) =
                            if condition_is_print || value_print_step.is_some() {
                                (None, None)
                            } else {
                                self.condition_steps()
                            };
                        // Outside a condition the innermost call's own position
                        // still decides, as the non-trailing path does: an
                        // `Int` result in a `Bool` slot is compared, a `Bool`
                        // result in an `Int` slot is replaced.
                        let local_step = local_step.or_else(|| {
                            self.calls
                                .last()
                                .and_then(|frame| match CallStep::of(frame) {
                                    CallStep::Compare(operand) => Some(if operand {
                                        COMPARE_OPERAND_STEP
                                    } else {
                                        COMPARE_CALL_STEP
                                    }),
                                    CallStep::Replace(text) => Some(text),
                                    _ => None,
                                })
                        });
                        // When an enclosing call frame is replaced as a whole,
                        // the innermost call's own step repairs an expression
                        // that replacement discards, so it is dropped.
                        let local_step = if self.replaced_enclosing_call().is_some() {
                            None
                        } else {
                            local_step
                        };
                        // A trailing comma closes the current call before
                        // naming the enclosing calls' remaining parameters
                        // and the condition steps, so the completion stays in
                        // the order the source must be written.
                        let (tail, outer_named, tail_terminal) = self.enclosing_argument_tail();
                        // An enclosing operator whose result conflicts with
                        // the value position around it names the replacement,
                        // as the non-trailing path does. A step already in the
                        // suffix or the enclosing tail that names the
                        // replacement (a unit call's move wording) already
                        // covers it.
                        let names_replacement =
                            |text: &str| text.contains("replace the expression with a value");
                        let inner_names_replacement = names_replacement(&suffix)
                            || local_step.is_some_and(names_replacement)
                            || names_replacement(&tail);
                        let operator_replacement =
                            if self.condition_base().is_none() && !inner_names_replacement {
                                self.enclosing_result_replacement()
                            } else {
                                None
                            };
                        // Replacing the whole enclosing operator expression
                        // makes an inner step that only fixes that expression
                        // moot, so it is dropped.
                        let local_step = if operator_replacement.is_some() {
                            None
                        } else {
                            local_step
                        };
                        let local = local_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        let operator = operator_replacement
                            .as_ref()
                            .map(|(replacement, _)| format!(", then {replacement}"))
                            .unwrap_or_default();
                        let operator_parens = operator_replacement
                            .as_ref()
                            .map(|(_, parens)| *parens)
                            .unwrap_or(0);
                        let condition = if local_step == Some(MOVE_CALL_STEP) || tail_terminal {
                            String::new()
                        } else {
                            condition_step
                                .map(|step| format!(", {step}"))
                                .unwrap_or_default()
                        };
                        let tail = if local_step == Some(MOVE_CALL_STEP) {
                            // The moved innermost call is part of the
                            // condition that gets replaced, so the frames
                            // further out are discarded with it: name
                            // nothing of theirs (the terminal branch below
                            // also leaves their closers unowed).
                            String::new()
                        } else {
                            tail
                        };
                        let current_named = if nested_print
                            || value_print_step.is_some()
                            || nested_unit_step.is_some()
                        {
                            // The move sentence above already names the
                            // `print` call's `)`: one for a nested `print` and
                            // one for the value-position step.
                            1
                        } else if !tail.is_empty()
                            || local_step.is_some()
                            || condition_step.is_some()
                            || !operator.is_empty()
                        {
                            suffix.push_str(", add `)` to close the argument list");
                            1
                        } else {
                            0
                        };
                        let suffix = format!("{suffix}{local}{tail}{operator}{condition}");
                        let base = if (local_step == Some(MOVE_CALL_STEP) || tail_terminal)
                            && self.condition_base().is_some()
                        {
                            // The moved call replaces the condition, so
                            // the frames further out are discarded with
                            // it: only the closers outside the condition
                            // (and the condition block) stay owed.
                            let block = self.condition_base().unwrap();
                            self.eof_help_for(
                                &self.open_closers[..block],
                                "an expression",
                                &suffix,
                                &[Closer::Block],
                            )
                        } else {
                            self.eof_help_for_accounted(
                                &self.open_closers,
                                "an expression",
                                &suffix,
                                &[],
                                outer_named + current_named + operator_parens,
                            )
                        };
                        self.calls.pop();
                        self.open_closers.pop();
                        return Err(Diagnostic::new(
                            codes::E0201,
                            self.peek().location,
                            "expected an expression, found end of file",
                            "the grammar of Reef does not allow this token here.",
                            base,
                        ));
                    }
                }
                TokenKind::RParen => {
                    self.bump();
                    break;
                }
                _ => {
                    let token = self.peek().clone();
                    let help = if token.kind == TokenKind::Eof {
                        self.eof_argument_list_help(args.len())
                    } else {
                        "add `)` to close the argument list, or add `,` and another argument."
                            .to_string()
                    };
                    self.calls.pop();
                    self.open_closers.pop();
                    return Err(Diagnostic::new(
                        codes::E0201,
                        token.location,
                        format!(
                            "expected `,` or `)` after an argument, found {}",
                            describe(&token.kind)
                        ),
                        "the grammar of Reef does not allow this token here.",
                        help,
                    ));
                }
            }
        }
        self.calls.pop();
        self.open_closers.pop();
        Ok((args, 1 + tallest))
    }
}
