//! Argument list parsing and its completion helpers.
//!
//! `arguments` parses one call's argument list, and the helpers here
//! describe the remaining parameters and closers of nested calls.

use super::*;

impl Parser<'_> {
    /// The typed samples for every argument still owed by a declared
    /// callee after `given` arguments, joined for one suggestion. Unknown
    /// callees and satisfied arities fall back to the next single sample.
    fn remaining_argument_samples(&self, given: usize) -> String {
        let single = self.next_argument_sample(given);
        let Some(callee) = self.current_callee() else {
            return single.to_string();
        };
        let Some(sig) = self.declared.get(callee) else {
            return single.to_string();
        };
        if given >= sig.params.len() {
            return single.to_string();
        }
        let samples: Vec<&str> = sig.params[given..]
            .iter()
            .map(|ty| match ty {
                Type::Int => "0",
                Type::Bool => "false",
            })
            .collect();
        samples.join(", ")
    }

    /// The parameter-type sample for the next argument of a declared
    /// callee, or `0` when the callee or its next parameter is unknown.
    fn next_argument_sample(&self, given: usize) -> &'static str {
        let Some(callee) = self.current_callee() else {
            return "0";
        };
        match self
            .declared
            .get(callee)
            .and_then(|sig| sig.params.get(given))
        {
            Some(Type::Bool) => "false",
            _ => "0",
        }
    }

    /// Describes what the calls enclosing the innermost argument list still
    /// need once that list closes: the remaining parameters of each enclosing
    /// call and its closing `)`, innermost first. Returns
    /// the text and how many `)` closers it already names.
    fn enclosing_argument_tail(&self) -> (String, usize) {
        let frames = self.calls.len();
        if frames < 2 {
            return (String::new(), 0);
        }
        let mut out = String::new();
        let mut named_parens = 0usize;
        for k in (0..frames - 1).rev() {
            let Some(frame) = self.calls.get(k) else {
                break;
            };
            let Some(index) = frame.argument_index else {
                break;
            };
            let Some(sig) = self.declared.get(&frame.callee) else {
                break;
            };
            let mut missing = Vec::new();
            for ty in sig.params.iter().skip(index + 1) {
                missing.push(match ty {
                    Type::Int => "0",
                    Type::Bool => "false",
                });
            }
            if !missing.is_empty() {
                out.push_str(&format!(
                    ", add `, {}` for the remaining parameter{} and `)` to close the argument list",
                    missing.join(", "),
                    if missing.len() > 1 { "s" } else { "" }
                ));
            } else {
                out.push_str(", add `)` to close the argument list");
            }
            named_parens += 1;
        }
        (out, named_parens)
    }

    /// The sample value for a required slot type, or `0` when unknown.
    fn slot_sample(ty: Option<HType>) -> &'static str {
        match ty {
            Some(HType::Bool) => "false",
            _ => "0",
        }
    }

    /// The move-to-statement step for a `print` that sits as the whole value
    /// of a `let` initializer, `return` value or assignment value (not a
    /// condition and not a call argument), with no enclosing call.
    fn print_value_position_step(&self) -> Option<String> {
        let constraint = self.enclosing_constraint()?;
        let (declared, sample) = match constraint.required {
            Some(HType::Int) => ("Int", "0"),
            Some(HType::Bool) => ("Bool", "false"),
            _ => ("", ""),
        };
        match constraint.origin {
            ConstraintOrigin::LetInit => Some(if declared.is_empty() {
                "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value such as `0`".to_string()
            } else {
                format!(
                    "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                )
            }),
            ConstraintOrigin::ReturnValue if !declared.is_empty() => Some(format!(
                "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
            )),
            ConstraintOrigin::Assignment if !declared.is_empty() => Some(format!(
                "add `)` to close the `print` call, write `;` after it, move the `print` before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
            )),
            _ => None,
        }
    }

    /// The end-of-file help for an argument list cut off after an argument:
    /// arity-aware for a declared callee, condition-aware for `print` inside
    /// a condition, and a single sentence.
    fn eof_argument_list_help(&self, given: usize) -> String {
        let callee = self.current_callee();
        if let Some(block) = self.condition_base() {
            if callee == Some("print") && self.calls.len() == 1 {
                return self.eof_help_for(
                    &self.open_closers[..block],
                    "`{` to start a block",
                    "add `)` to close the argument list, write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                    &[Closer::Block],
                );
            }
        }
        match callee {
            Some("print") => {
                // `print` takes a variadic list; a finished list closes with
                // `)`. When it sits inside another call's argument list, the
                // `print(...)` itself must move to a statement (E1111) and
                // the enclosing slot takes a value of its parameter type.
                if self.calls.len() >= 2 {
                    let destination = if self.condition_base().is_some() {
                        "condition"
                    } else {
                        "enclosing call"
                    };
                    let suffix = format!(
                        "add `)` to close the `print` call, move the `print(...)` statement before the {destination}, and {}",
                        self.enclosing_slot_value()
                    );
                    return self.eof_help_with_outer("`)`", &suffix);
                }
                // A `print` in a value position cannot be a value: name the
                // value the position still needs after the statement moves,
                // choosing the wording from the constraint's origin so a
                // `return` value or assignment is not called a `let`.
                if let Some(constraint) = self.enclosing_constraint() {
                    let typed = constraint.required.map(|required| match required {
                        HType::Int => ("Int", "0"),
                        HType::Bool => ("Bool", "false"),
                        HType::Unit => ("", ""),
                    });
                    let suffix = match (typed, constraint.origin) {
                        (Some((declared, sample)), ConstraintOrigin::ReturnValue) => Some(format!(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                        )),
                        (Some((declared, sample)), ConstraintOrigin::Assignment) => Some(format!(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
                        )),
                        (Some((declared, sample)), ConstraintOrigin::LetInit) => Some(format!(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                        )),
                        (Some((declared, sample)), ConstraintOrigin::Operand) => Some(format!(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
                        )),
                        (Some((declared, sample)), ConstraintOrigin::Argument) => Some(format!(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the call, and pass a value of type `{declared}` (such as `{sample}`) instead"
                        )),
                        (None, ConstraintOrigin::LetInit) => Some(
                            "add `)` to close the `print` call, write `;` after it, move the `print` before the `let`, and initialize the variable with a value such as `0`".to_string()
                        ),
                        _ => None,
                    };
                    if let Some(suffix) = suffix {
                        return self.eof_help("`)`", &suffix, &[]);
                    }
                }
                self.eof_help("`)`", "add `)` to close the argument list", &[])
            }
            Some(name) => match self.declared.get(name).cloned() {
                Some(sig) if given > sig.params.len() => self.eof_help_with_outer(
                    "`)`",
                    "remove the extra argument and add `)` to close the argument list",
                ),
                Some(sig) if given < sig.params.len() => {
                    let mut missing = Vec::new();
                    for ty in &sig.params[given..] {
                        missing.push(match ty {
                            Type::Int => "0",
                            Type::Bool => "false",
                        });
                    }
                    let base = format!(
                        "add `, {}` for the remaining parameter{} and `)` to close the argument list",
                        missing.join(", "),
                        if missing.len() > 1 { "s" } else { "" }
                    );
                    self.eof_help_with_outer("`)`", &base)
                }
                _ => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
            },
            None => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
        }
    }

    /// The completion steps a call whose argument list is cut off at end of
    /// file still needs inside a condition. Returns the
    /// step for the call's own position first, which must precede the
    /// enclosing calls' remaining parameters, and the step for the whole
    /// condition second, after every enclosing call closes.
    ///
    /// The call's own position is its innermost constraint. A call whose
    /// `Int` result fills a `Bool` operand or parameter is compared with an
    /// `Int` value (in parentheses for an operand so `!` and `==` keep the
    /// call as their operand), and a unit call moves to a statement; a call
    /// that already fits its position is left alone. The condition's own
    /// type decides the second step: a top-level operator inside the
    /// condition, or the outermost call when no operator sits there, is
    /// compared when it produces an `Int` and moved when it produces unit.
    /// An inner call feeding an outer `Bool` parameter slot therefore never
    /// compares its own result, and an operator that already produces the
    /// condition's `Bool` adds nothing.
    fn condition_steps(&self) -> (Option<&'static str>, Option<&'static str>) {
        const COMPARE_CALL: &str =
            "then compare the call's result with an `Int` value (such as `== 0`)";
        // A comparison in an operand position needs its own parentheses so
        // `!` and `==` keep the call as their operand: `!(n(...) == 0)`.
        const COMPARE_OPERAND: &str = "then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)";
        const COMPARE_CONDITION: &str =
            "then compare the condition with an `Int` value (such as `== 0`)";
        const MOVE_CALL: &str = "write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";
        const MOVE_PRINT: &str = "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";

        let Some(block) = self.condition_base() else {
            return (None, None);
        };
        // A `print` gets its own move instruction from its caller.
        let callee = self.current_callee();
        if callee == Some("print") {
            return (None, None);
        }
        let call_result = callee.and_then(|name| self.call_result_type(name));
        let mut local = None;
        if let Some(required) = self.enclosing_requirement() {
            match (required, call_result) {
                (HType::Bool, Some(HType::Int)) => {
                    let operand = self
                        .enclosing_constraint()
                        .is_some_and(|constraint| constraint.origin != ConstraintOrigin::Argument);
                    local = Some(if operand {
                        COMPARE_OPERAND
                    } else {
                        COMPARE_CALL
                    });
                }
                // Once the call moves to a statement the condition itself is
                // replaced, so no further comparison applies.
                (_, Some(HType::Unit)) => return (Some(MOVE_CALL), None),
                _ => {
                    if call_result != Some(required) {
                        return (None, None);
                    }
                }
            }
        }
        let top_operator = self
            .enclosing_results
            .iter()
            .find(|enclosing| enclosing.call_depth == 0 && enclosing.open_len > block)
            .map(|enclosing| enclosing.result);
        let nested = self.calls.len() > 1;
        let (condition_result, compare) = match top_operator {
            Some(result) => (Some(result), COMPARE_CONDITION),
            None => (
                self.calls
                    .first()
                    .and_then(|frame| self.call_result_type(&frame.callee)),
                if nested {
                    COMPARE_CONDITION
                } else {
                    COMPARE_CALL
                },
            ),
        };
        let condition = match condition_result {
            Some(HType::Int) => Some(compare),
            Some(HType::Unit) if self.calls.first().is_some_and(|f| f.callee == "print") => {
                Some(MOVE_PRINT)
            }
            Some(HType::Unit) => Some(MOVE_CALL),
            _ => None,
        };
        (local, condition)
    }

    /// The value the enclosing call's parameter slot needs when the inner
    /// `print` moves to a statement, naming the type when it is declared.
    fn enclosing_slot_value(&self) -> String {
        let frames = self.calls.len();
        let frame = self.calls.get(frames.saturating_sub(2));
        let index = frame.and_then(|frame| frame.argument_index);
        let name = frame.map(|frame| frame.callee.as_str());
        let slot = match (name, index) {
            (Some(name), Some(index)) => self
                .declared
                .get(name)
                .and_then(|sig| sig.params.get(index))
                .map(|ty| match ty {
                    Type::Int => HType::Int,
                    Type::Bool => HType::Bool,
                }),
            _ => None,
        };
        match slot {
            Some(HType::Bool) => "pass a value of type `Bool` such as `false` instead".to_string(),
            _ => format!("pass a value such as `{}` instead", Self::slot_sample(slot)),
        }
    }

    /// `eof_help` plus the parameters the enclosing calls still owe once the
    /// innermost argument list closes, and any condition
    /// result step after them. The `)` each named enclosing
    /// call will close is dropped from the owed list.
    fn eof_help_with_outer(&self, what: &str, suffix: &str) -> String {
        let (tail, named_parens) = self.enclosing_argument_tail();
        let (local_step, condition_step) = self.condition_steps();
        let local = local_step
            .map(|step| format!(", {step}"))
            .unwrap_or_default();
        let condition = condition_step
            .map(|step| format!(", {step}"))
            .unwrap_or_default();
        if tail.is_empty() {
            self.eof_help(what, &format!("{suffix}{local}{condition}"), &[])
        } else {
            self.eof_help_for_accounted(
                &self.open_closers,
                what,
                &format!("{suffix}{local}{tail}{condition}"),
                &[],
                named_parens,
            )
        }
    }

    /// Parses the argument list of a call after its opening `(` and consumes
    /// the closing `)`.
    ///
    /// Returns the arguments and the number of levels the call adds below the
    /// level it is parsed at: a call with no arguments adds none, and a call
    /// with arguments adds one above its tallest argument.
    pub(super) fn arguments(&mut self, callee: &str) -> Result<(Vec<Expr>, u32), Diagnostic> {
        let mut args = Vec::new();
        self.open_closers.push(Closer::Paren);
        self.calls.push(CallFrame {
            callee: callee.to_string(),
            argument_index: None,
            result: self.call_result_type(callee),
        });
        if self.peek().kind == TokenKind::RParen {
            self.bump();
            self.calls.pop();
            self.open_closers.pop();
            return Ok((args, 0));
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
                        let value_print_step =
                            if is_print && !condition_is_print && self.calls.len() == 1 {
                                self.print_value_position_step()
                            } else {
                                None
                            };
                        if let Some(step) = &value_print_step {
                            suffix.push_str(&format!(", {step}"));
                        }
                        let (local_step, condition_step) =
                            if condition_is_print || value_print_step.is_some() {
                                (None, None)
                            } else {
                                self.condition_steps()
                            };
                        let local = local_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        let condition = condition_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        // A trailing comma closes the current call before
                        // naming the enclosing calls' remaining parameters
                        // and the condition steps, so the completion stays in
                        // the order the source must be written.
                        let (tail, outer_named) = self.enclosing_argument_tail();
                        let current_named = if nested_print {
                            // The move sentence above already names the
                            // `print` call's `)`.
                            1
                        } else if !tail.is_empty()
                            || local_step.is_some()
                            || condition_step.is_some()
                        {
                            suffix.push_str(", add `)` to close the argument list");
                            1
                        } else {
                            0
                        };
                        let suffix = format!("{suffix}{local}{tail}{condition}");
                        let base = self.eof_help_for_accounted(
                            &self.open_closers,
                            "an expression",
                            &suffix,
                            &[],
                            outer_named + current_named,
                        );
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
