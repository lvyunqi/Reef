//! Call-frame, chain-tail and unit-call move steps for argument-list help.
use super::*;

impl Parser<'_> {
    /// The shared walk over the enclosing call frames, innermost first: each
    /// frame's remaining parameters and its closing `)`, the parenthesised
    /// groups between frames, and the position step each frame needs inside a
    /// condition. `skip_innermost` leaves the innermost call frame out (its
    /// own argument list is the one being closed); `named` is the group
    /// closer the calling message names, which counts the groups inside a
    /// frame whose argument list contains it.
    pub(in crate::parser::argument_help) fn enclosing_chain_tail(
        &self,
        skip_innermost: bool,
        named: Option<usize>,
    ) -> ChainTail {
        let frames = self.calls.len();
        let in_condition = self.condition_base().is_some();
        let mut out = String::new();
        let mut named_parens = 0usize;
        let mut terminal = false;
        // An inner call whose result cannot fit its position stops the chain:
        // the steps further out would describe a program that still fails.
        // Replacing the whole enclosing operator expression also makes the
        // per-call steps moot, so they are skipped then.
        // When an enclosing call in the chain is itself replaced, the steps
        // inside it (argument fixes, comparisons, replacements) are moot:
        // only that frame's replacement is named.
        let replacing = if self.replaces_enclosing_expression() {
            None
        } else {
            (0..frames.saturating_sub(1)).find_map(|k| match CallStep::of(&self.calls[k]) {
                CallStep::Replace(text) => Some((k, text)),
                _ => None,
            })
        };
        let mut steps_open = !self.replaces_enclosing_expression()
            && self
                .calls
                .last()
                .is_some_and(|frame| !matches!(CallStep::of(frame), CallStep::Unfixable));
        let limit = if skip_innermost {
            frames.saturating_sub(1)
        } else {
            frames
        };
        for k in (0..limit).rev() {
            let replaced = replacing.is_some_and(|(replace_at, _)| k == replace_at)
                || self.replaces_enclosing_expression();
            let Some((closers, parens)) = self.frame_closers(k, frames, named, replaced) else {
                break;
            };
            out.push_str(&closers);
            named_parens += parens;
            // A frame inside the replaced one has its step discarded; the
            // replacing frame names its own edit, and the frames outside it
            // still check their positions against the replacement value.
            if let Some((replace_at, text)) = replacing {
                if k > replace_at {
                    continue;
                }
                if k == replace_at {
                    out.push_str(&format!(", {text}"));
                    steps_open = true;
                    continue;
                }
            }
            if steps_open {
                let step = self.frame_step(k, in_condition);
                out.push_str(&step.text);
                if step.closes_steps {
                    steps_open = false;
                }
                if step.terminal {
                    terminal = true;
                    break;
                }
            }
        }
        ChainTail {
            text: out,
            named_parens,
            terminal,
        }
    }

    /// The closer and argument text one enclosing call frame adds: the
    /// parenthesised groups between it and the next frame, its remaining
    /// parameters, and its closing `)`. Returns the text and how many `)`
    /// closers it names, or `None` when the frame has no open argument list
    /// or no declaration to read.
    fn frame_closers(
        &self,
        k: usize,
        frames: usize,
        named: Option<usize>,
        replaced: bool,
    ) -> Option<(String, usize)> {
        let frame = self.calls.get(k)?;
        let index = frame.argument_index?;
        let sig = self.declared.get(&frame.callee)?;
        let mut out = String::new();
        let mut named_parens = 0usize;
        let groups = if k + 1 == frames {
            named.map_or(0, |named| {
                if frame.paren_index < named {
                    self.open_closers[frame.paren_index + 1..named]
                        .iter()
                        .filter(|closer| matches!(closer, Closer::GroupParen))
                        .count()
                } else {
                    0
                }
            })
        } else {
            self.groups_between(k, k + 1)
        };
        if groups > 0 {
            if groups == 1 {
                out.push_str(", add `)` to close the parenthesised expression");
            } else {
                out.push_str(&format!(
                    ", add `{}` to close the {groups} parenthesised expressions",
                    ")".repeat(groups)
                ));
            }
            named_parens += groups;
        }
        let mut missing = Vec::new();
        for ty in sig.params.iter().skip(index + 1) {
            missing.push(self.type_sample(*ty));
        }
        // The open argument is the frame's `index + 1`-th: past the
        // declared arity the completion must drop an argument, not
        // only close the list (`n2(1, 2, n(1` with two parameters).
        let given = index + 1;
        if given > sig.params.len() && !replaced {
            let extra = given - sig.params.len();
            if extra == 1 {
                out.push_str(", remove the extra argument and add `)` to close the argument list");
            } else {
                out.push_str(&format!(
                    ", remove the {extra} extra arguments and add `)` to close the argument list"
                ));
            }
        } else if !missing.is_empty() {
            out.push_str(&format!(
                ", add `, {}` for the remaining parameter{} and `)` to close the argument list",
                missing.join(", "),
                if missing.len() > 1 { "s" } else { "" }
            ));
        } else {
            out.push_str(", add `)` to close the argument list");
        }
        named_parens += 1;
        Some((out, named_parens))
    }

    /// The position step one enclosing frame adds after its closer.
    fn frame_step(&self, k: usize, in_condition: bool) -> FrameStep {
        let mut step = FrameStep::default();
        let Some(frame) = self.calls.get(k) else {
            return step;
        };
        match CallStep::of(frame) {
            CallStep::Fits => {}
            CallStep::MoveCall => {
                if !in_condition {
                    if k >= 1 {
                        // The frame feeds another call's argument list: like
                        // the innermost branches, it moves to a statement and
                        // the slot takes a value (`take(u(n(1`).
                        step.text = format!(
                            ", write `;` after it, move the call before the enclosing call, and {}",
                            self.slot_value_of(k - 1)
                        );
                    } else {
                        // The move wording names the condition; outside one
                        // the outermost unit call's edit is named by the
                        // value-position helper, so no step follows for it.
                        step.closes_steps = true;
                    }
                } else {
                    step.text = format!(", {MOVE_CALL_STEP}");
                    step.terminal = true;
                }
            }
            CallStep::Compare(operand) => {
                let text = if operand {
                    COMPARE_OPERAND_STEP
                } else {
                    COMPARE_CALL_STEP
                };
                step.text = format!(", {text}");
            }
            CallStep::Replace(text) => step.text = format!(", {text}"),
            CallStep::Unfixable => step.closes_steps = true,
        }
        step
    }

    /// The move-to-statement step for a `print` or unit call that sits as the
    /// whole value of a `let` initializer, `return` value or assignment value
    /// (not a condition and not a call argument), with no enclosing call.
    /// `is_print` only changes the wording: a `print` statement versus a call.
    fn unit_call_value_step(&self, is_print: bool) -> Option<UnitCallStep> {
        let constraint = self.enclosing_constraint()?;
        let (declared, sample) = match constraint.required {
            Some(HType::Int) => ("Int", "0"),
            Some(HType::Bool) => ("Bool", "false"),
            Some(HType::Record(record)) => (record.name, record.sample),
            Some(HType::Variant(variant)) => (variant.name, variant.sample),
            _ => ("", ""),
        };
        let (noun, call, before) = if is_print {
            ("`print` call", "`print`", "`print`")
        } else {
            ("call", "call", "call")
        };
        let close = format!("`)` to close the {noun}");
        match constraint.origin {
            ConstraintOrigin::LetInit => Some(UnitCallStep::new(
                close,
                if declared.is_empty() {
                    format!(
                        "write `;` after it, move the {before} before the `let`, and initialize the variable with a value such as `0`"
                    )
                } else {
                    format!(
                        "write `;` after it, move the {before} before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    )
                },
                false,
            )),
            ConstraintOrigin::ReturnValue if !declared.is_empty() => Some(UnitCallStep::new(
                close,
                format!(
                    "write `;` after it, move the {call} before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                ),
                false,
            )),
            ConstraintOrigin::Assignment if !declared.is_empty() => Some(UnitCallStep::new(
                close,
                format!(
                    "write `;` after it, move the {call} before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
                ),
                false,
            )),
            ConstraintOrigin::Operand if !declared.is_empty() => {
                // An operator whose own result conflicts with the position
                // around it is replaced as a whole, so the value named is the
                // outer position's type, not the operand's.
                if let Some(outer) = self.enclosing_result_requirement() {
                    let (name, sample) = match outer {
                        HType::Bool => ("Bool", "true"),
                        _ => ("Int", "0"),
                    };
                    return Some(UnitCallStep::new(
                        close,
                        format!(
                            "write `;` after it, move the {call} before the statement, and replace the expression with a value of type `{name}` (such as `{sample}`)"
                        ),
                        true,
                    ));
                }
                Some(UnitCallStep::new(
                    close,
                    format!(
                        "write `;` after it, move the {call} before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
                    ),
                    false,
                ))
            }
            _ => None,
        }
    }

    /// The move-to-statement step for a unit call or `print` in a `return`
    /// value inside a function that returns no value: close the call, move it
    /// before the `return`, and write `return;`.
    fn unit_call_return_step(&self, is_print: bool) -> Option<UnitCallStep> {
        if self.in_return_value() && (!self.function_returns_value || self.function_is_main) {
            let (noun, before) = if is_print {
                ("`print` call", "`print`")
            } else {
                ("call", "call")
            };
            Some(UnitCallStep::new(
                format!("`)` to close the {noun}"),
                format!(
                    "write `;` after it, move the {before} before the `return`, and write `return;` without a value"
                ),
                false,
            ))
        } else {
            None
        }
    }

    /// The statement move a unit callee needs in a value position: the
    /// enclosing constraint's step when it has one, else the return-value
    /// step of a function that returns no value.
    pub(in crate::parser::argument_help) fn unit_call_step(
        &self,
        is_print: bool,
    ) -> Option<UnitCallStep> {
        self.unit_call_value_step(is_print)
            .or_else(|| self.unit_call_return_step(is_print))
    }

    /// The completion for a `print` keyword cut off before its `(` in a
    /// statement position: `print()` is a legal statement (REQ-060), so the
    /// missing `()` and the owed closers are the whole edit. A value
    /// position keeps its move step and stays prose-only, and so does a
    /// completion whose statement-like marker is not directly below the
    /// missing text (for example a parenthesised `print`).
    pub(in crate::parser::argument_help) fn print_keyword_plain_help(
        &self,
    ) -> (String, Option<RepairAction>) {
        let what = Expected::opening("(` after `print`", "()");
        let opener = "write `()` after `print`";
        let plain = "write `()` after `print` to give an empty argument list";
        if let Some(suffix) = self.print_move_step(opener) {
            return (self.eof_help(what, &suffix, &[]), None);
        }
        let (text, repair) = self.eof_help_with_repair(what, plain, &[]);
        if self.append_completes_statement() {
            (text, repair)
        } else {
            (text, None)
        }
    }

    /// The completion for a `print(` cut off right after its opening `(`
    /// in a single call frame outside a condition, with the append action
    /// when closing the list completes the statement: `print()` is already
    /// a legal statement (REQ-060), so the missing `)` and the owed closers
    /// are the whole edit. A value position keeps its move step and stays
    /// prose-only, and so does a completion the shared tail logic refuses to
    /// append (a value-returning function body still owes its tail value).
    pub(in crate::parser::argument_help) fn print_empty_list_help(
        &self,
    ) -> (String, Option<RepairAction>) {
        let what = Expected::naming("`)`", NamedCloser::Paren);
        let opener = "add `)` to close the `print` call";
        let plain = "add `)` to close the argument list";
        if let Some(suffix) = self.print_move_step(opener) {
            return (self.eof_help(what, &suffix, &[]), None);
        }
        let (text, repair) = self.eof_help_with_repair(what, plain, &[]);
        if self.append_completes_statement() {
            (text, repair)
        } else {
            (text, None)
        }
    }

    /// The completion steps a call whose argument list is cut off at end of
    /// file still needs inside a condition: the step for the call's own
    /// position, which precedes the enclosing calls' remaining parameters,
    /// and the step for the whole condition, which follows every enclosing
    /// call's closer. Each enclosing call on the chain is checked in turn:
    /// its result must fit the position around it, whether that is an
    /// operator operand or an outer parameter slot, so a call that produces
    /// an `Int` for a `Bool` position is compared (in parentheses for an
    /// operand) and a unit call moves to a statement. A call that already
    /// fits its position adds nothing, and an `Int` condition result is
    /// compared while a `Bool` one is already the condition's value.
    pub(in crate::parser::argument_help) fn condition_steps(
        &self,
    ) -> (Option<StepClause>, Option<StepClause>) {
        let Some(block) = self.condition_base() else {
            return (None, None);
        };
        // A `print` gets its own move instruction from its caller, but an
        // enclosing call can still make the whole condition unit-valued,
        // so the condition-level step below still applies.
        let callee = self.current_callee();
        if callee == Some("print") {
            let top_operator = self
                .enclosing_results
                .iter()
                .find(|enclosing| enclosing.call_depth == 0 && enclosing.open_len > block)
                .map(|enclosing| enclosing.result);
            let condition_result = match top_operator {
                Some(result) => Some(result),
                None => self
                    .calls
                    .first()
                    .and_then(|frame| self.call_result_type(&frame.callee)),
            };
            let condition = match condition_result {
                Some(HType::Int) => Some(StepClause::plain(COMPARE_CONDITION_STEP)),
                Some(HType::Unit) => Some(StepClause::move_call()),
                _ => None,
            };
            return (None, condition);
        }
        let mut local = None;
        if let Some(frame) = self.calls.last() {
            match CallStep::of(frame) {
                CallStep::Compare(operand) => {
                    local = Some(StepClause::plain(if operand {
                        COMPARE_OPERAND_STEP
                    } else {
                        COMPARE_CALL_STEP
                    }));
                }
                CallStep::Replace(text) => local = Some(StepClause::plain(text)),
                CallStep::MoveCall => return (Some(StepClause::move_call()), None),
                CallStep::Fits => {}
                CallStep::Unfixable => return (None, None),
            }
        }
        let top_operator = self
            .enclosing_results
            .iter()
            .find(|enclosing| enclosing.call_depth == 0 && enclosing.open_len > block)
            .map(|enclosing| enclosing.result);
        let nested = self.calls.len() > 1;
        let (condition_result, compare) = match top_operator {
            Some(result) => (Some(result), COMPARE_CONDITION_STEP),
            None => (
                self.calls
                    .first()
                    .and_then(|frame| self.call_result_type(&frame.callee)),
                if nested {
                    COMPARE_CONDITION_STEP
                } else {
                    COMPARE_CALL_STEP
                },
            ),
        };
        let condition = match condition_result {
            Some(HType::Int) => Some(StepClause::plain(compare)),
            Some(HType::Unit) if self.calls.first().is_some_and(|f| f.callee == "print") => {
                Some(StepClause::plain(MOVE_PRINT_STEP))
            }
            Some(HType::Unit) => Some(StepClause::move_call()),
            _ => None,
        };
        (local, condition)
    }

    /// The innermost call's own position step outside a condition: an `Int`
    /// result in a `Bool` slot is compared, a `Bool` result in an `Int`
    /// slot is replaced. `None` when the call already fits or produces no
    /// step this completion names.
    pub(in crate::parser::argument_help) fn innermost_call_step(&self) -> Option<StepClause> {
        self.calls
            .last()
            .and_then(|frame| match CallStep::of(frame) {
                CallStep::Compare(operand) => Some(StepClause::plain(if operand {
                    COMPARE_OPERAND_STEP
                } else {
                    COMPARE_CALL_STEP
                })),
                CallStep::Replace(text) => Some(StepClause::plain(text)),
                _ => None,
            })
    }

    /// The step the innermost call's own position needs: the condition step
    /// when the call sits in a condition, otherwise the call's own position
    /// outside one (an `Int` result in a `Bool` slot is compared, a `Bool`
    /// result in an `Int` slot is replaced). `None` when an enclosing call
    /// frame is replaced as a whole, because that replacement discards the
    /// expression the inner step would repair.
    pub(in crate::parser::argument_help) fn enclosing_local_step(
        &self,
        condition_local: Option<StepClause>,
    ) -> Option<StepClause> {
        if self.replaced_enclosing_call().is_some() {
            return None;
        }
        condition_local.or_else(|| self.innermost_call_step())
    }
}
