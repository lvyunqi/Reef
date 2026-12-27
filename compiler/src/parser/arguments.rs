//! Argument list parsing and its completion helpers.
//!
//! `arguments` parses one call's argument list, and the helpers here
//! describe the remaining parameters and closers of nested calls.

use super::*;

const COMPARE_CALL_STEP: &str =
    "then compare the call's result with an `Int` value (such as `== 0`)";
const COMPARE_OPERAND_STEP: &str = "then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)";
const COMPARE_CONDITION_STEP: &str =
    "then compare the condition with an `Int` value (such as `== 0`)";
const MOVE_CALL_STEP: &str = "write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";
const MOVE_PRINT_STEP: &str = "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";

/// The step one call's own result needs inside a condition to fit the
/// position around it.
#[derive(Clone, Copy)]
enum CallStep {
    /// The result fits the position, or the position places no requirement.
    Fits,
    /// Compare the `Int` result with an `Int` value; `true` when the call is
    /// an operator operand, so the comparison needs its own parentheses.
    Compare(bool),
    /// A unit call moves to a statement and the condition is replaced.
    MoveCall,
    /// The result has the other value type; replace the call with a value
    /// of the required type.
    Replace(&'static str),
    /// The result cannot be repaired by a step this completion names.
    Unfixable,
}

impl CallStep {
    /// The step for one call frame: a call whose `Int` result fills a `Bool`
    /// position is compared, a unit call moves to a statement, and a call
    /// that already fits is left alone.
    fn of(frame: &CallFrame) -> Self {
        let Some(required) = frame.outer else {
            return Self::Fits;
        };
        match (required, frame.result) {
            (HType::Bool, Some(HType::Int)) => Self::Compare(frame.outer_is_operand),
            (_, Some(HType::Unit)) => Self::MoveCall,
            (HType::Int, Some(HType::Bool)) => {
                Self::Replace("then replace the call with an `Int` value (such as `0`)")
            }
            _ if frame.result != Some(required) => Self::Unfixable,
            _ => Self::Fits,
        }
    }
}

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

    /// How many parenthesised groups wrap the inner call inside the argument
    /// of the call that encloses it.
    fn groups_between(&self, outer: usize, inner: usize) -> usize {
        let (Some(outer_frame), Some(inner_frame)) = (self.calls.get(outer), self.calls.get(inner))
        else {
            return 0;
        };
        if outer_frame.paren_index >= inner_frame.paren_index {
            return 0;
        }
        self.open_closers[outer_frame.paren_index + 1..inner_frame.paren_index]
            .iter()
            .filter(|closer| matches!(closer, Closer::GroupParen))
            .count()
    }

    /// Describes what the calls enclosing the innermost argument list still
    /// need once that list closes: the parenthesised groups wrapping each
    /// inner call, the remaining parameters of each enclosing call and its
    /// closing `)`, innermost first, and the position step each enclosing
    /// call needs inside a condition. Returns the text and how many `)`
    /// closers it already names.
    fn enclosing_argument_tail(&self) -> (String, usize, bool) {
        let frames = self.calls.len();
        if frames < 2 {
            return (String::new(), 0, false);
        }
        let in_condition = self.condition_base().is_some();
        let mut out = String::new();
        let mut named_parens = 0usize;
        let mut terminal = false;
        // An inner call whose result cannot fit its position stops the chain:
        // the steps further out would describe a program that still fails.
        let mut steps_open = self
            .calls
            .last()
            .is_some_and(|frame| !matches!(CallStep::of(frame), CallStep::Unfixable));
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
            let groups = self.groups_between(k, k + 1);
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
            if steps_open {
                match CallStep::of(frame) {
                    CallStep::Fits => {}
                    CallStep::MoveCall => {
                        if !in_condition {
                            // The move wording names the condition; outside
                            // one a unit call's edit is named by its own
                            // branch, so no step follows for these frames.
                            steps_open = false;
                        } else {
                            out.push_str(&format!(", {MOVE_CALL_STEP}"));
                            terminal = true;
                            break;
                        }
                    }
                    CallStep::Compare(operand) => {
                        let text = if operand {
                            COMPARE_OPERAND_STEP
                        } else {
                            COMPARE_CALL_STEP
                        };
                        out.push_str(&format!(", {text}"));
                    }
                    CallStep::Replace(text) => {
                        out.push_str(&format!(", {text}"));
                    }
                    CallStep::Unfixable => {
                        steps_open = false;
                    }
                }
            }
        }
        // A unit call enclosing the chain sits in a value position, so after
        // its own `)` the value position still needs the move and a value
        // (review33 P2-07).
        if !terminal && let Some(step) = self.outer_unit_call_step() {
            out.push_str(&format!(", {step}"));
        }
        (out, named_parens, terminal)
    }

    /// The move-to-statement step for the outermost enclosing call when that
    /// call produces no value and sits in a `let`, assignment, `return` or
    /// operand position (not a condition and not another call's argument).
    fn outer_unit_call_step(&self) -> Option<String> {
        let frame = self.calls.first()?;
        let sig = self.declared.get(&frame.callee)?;
        if sig.returns.is_some() || self.condition_base().is_some() {
            return None;
        }
        // The innermost call's argument constraint has already been popped
        // when the completion runs, so each enclosing call leaves one
        // `Argument` entry on the stack and the position constraint is just
        // below them.
        let outer_index = self.constraints.len().checked_sub(self.calls.len())?;
        let constraint = self.constraints.get(outer_index)?;
        let (declared, sample) = match constraint.required {
            Some(HType::Int) => ("Int", "0"),
            Some(HType::Bool) => ("Bool", "false"),
            _ => ("", ""),
        };
        match constraint.origin {
            ConstraintOrigin::LetInit => Some(if declared.is_empty() {
                "write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0`".to_string()
            } else {
                format!(
                    "write `;` after it, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                )
            }),
            ConstraintOrigin::ReturnValue if !declared.is_empty() => Some(format!(
                "write `;` after it, move the call before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
            )),
            ConstraintOrigin::Assignment if !declared.is_empty() => Some(format!(
                "write `;` after it, move the call before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
            )),
            ConstraintOrigin::Operand if !declared.is_empty() => Some(format!(
                "write `;` after it, move the call before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
            )),
            _ => None,
        }
    }

    /// Whether the innermost open construct is a `return` value.
    fn in_return_value(&self) -> bool {
        let return_index = self
            .open_closers
            .iter()
            .rposition(|closer| *closer == Closer::ReturnValue);
        let brace_index = self
            .open_closers
            .iter()
            .rposition(|closer| *closer == Closer::Brace);
        match return_index {
            Some(index) => brace_index.is_none_or(|brace| index > brace),
            None => false,
        }
    }

    /// Describes what the calls enclosing the group being closed still
    /// need: the parenthesised groups wrapping it, each enclosing call's
    /// remaining parameters and closing `)`, and the position step each
    /// enclosing call needs inside a condition, innermost first. Returns
    /// the text and how many `)` closers it already names. `named` is the
    /// index of the group closer the message itself asks for.
    fn enclosing_group_tail(&self, named: usize) -> (String, usize, bool) {
        let frames = self.calls.len();
        if frames == 0 {
            return (String::new(), 0, false);
        }
        let in_condition = self.condition_base().is_some();
        let mut out = String::new();
        let mut named_parens = 0usize;
        let mut terminal = false;
        let mut steps_open = self
            .calls
            .last()
            .is_some_and(|frame| !matches!(CallStep::of(frame), CallStep::Unfixable));
        for k in (0..frames).rev() {
            let Some(frame) = self.calls.get(k) else {
                break;
            };
            let Some(index) = frame.argument_index else {
                break;
            };
            let Some(sig) = self.declared.get(&frame.callee) else {
                break;
            };
            let groups = if k + 1 == frames {
                if frame.paren_index < named {
                    self.open_closers[frame.paren_index + 1..named]
                        .iter()
                        .filter(|closer| matches!(closer, Closer::GroupParen))
                        .count()
                } else {
                    0
                }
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
            if steps_open {
                match CallStep::of(frame) {
                    CallStep::Fits => {}
                    CallStep::MoveCall => {
                        if !in_condition {
                            // The move wording names the condition; outside
                            // one a unit call's edit is named by its own
                            // branch, so no step follows for these frames.
                            steps_open = false;
                        } else {
                            out.push_str(&format!(", {MOVE_CALL_STEP}"));
                            terminal = true;
                            break;
                        }
                    }
                    CallStep::Compare(operand) => {
                        let text = if operand {
                            COMPARE_OPERAND_STEP
                        } else {
                            COMPARE_CALL_STEP
                        };
                        out.push_str(&format!(", {text}"));
                    }
                    CallStep::Replace(text) => {
                        out.push_str(&format!(", {text}"));
                    }
                    CallStep::Unfixable => {
                        steps_open = false;
                    }
                }
            }
        }
        (out, named_parens, terminal)
    }

    /// The end-of-file help for a group closing inside a call's argument:
    /// the group closes first, then the enclosing calls name their groups,
    /// remaining parameters and closers. `None` when no call encloses the
    /// group, so the ordinary closer list is already complete.
    pub(super) fn eof_group_in_call_help(&self) -> Option<String> {
        self.eof_group_call_help("write `)` to close the parenthesised expression")
    }

    /// The end-of-file help for a group whose inner value is replaced while
    /// the group sits inside a call argument: the replacement, the group's
    /// own `)`, then the enclosing calls' groups, remaining parameters and
    /// closers. `None` when no call encloses the group.
    pub(super) fn eof_group_replacement_help(&self, lead: &str) -> Option<String> {
        self.eof_group_call_help(lead)
    }

    /// `lead` followed by the enclosing calls' tail, with each closer the
    /// tail names dropped from the owed list. `None` when no call encloses
    /// the group or the tail is empty.
    fn eof_group_call_help(&self, lead: &str) -> Option<String> {
        let named = self.open_closers.len().checked_sub(1)?;
        if !self
            .calls
            .last()
            .is_some_and(|frame| frame.argument_index.is_some())
        {
            return None;
        }
        let (tail, named_parens, terminal) = self.enclosing_group_tail(named);
        if tail.is_empty() {
            return None;
        }
        let suffix = format!("{lead}{tail}");
        if terminal {
            // The moved call replaces the whole condition, so the frames
            // further out are discarded with it: only the closers outside
            // the condition (and the condition block itself) stay owed.
            let block = self.condition_base()?;
            return Some(self.eof_help_for(
                &self.open_closers[..block],
                "`)` to close the parenthesised expression",
                &suffix,
                &[Closer::Block],
            ));
        }
        Some(self.eof_help_for_accounted(
            &self.open_closers,
            "`)` to close the parenthesised expression",
            &suffix,
            &[],
            named_parens,
        ))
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
    /// The move-to-statement step for a call that produces no value in a
    /// `let` initializer, `return` value or assignment value (not a
    /// condition and not a call argument), with no enclosing call. `is_print`
    /// only changes the wording: a `print` statement versus a call.
    fn unit_call_value_step(&self, is_print: bool) -> Option<String> {
        let constraint = self.enclosing_constraint()?;
        let (declared, sample) = match constraint.required {
            Some(HType::Int) => ("Int", "0"),
            Some(HType::Bool) => ("Bool", "false"),
            _ => ("", ""),
        };
        let (noun, call, before) = if is_print {
            ("`print` call", "`print`", "`print`")
        } else {
            ("call", "call", "call")
        };
        match constraint.origin {
            ConstraintOrigin::LetInit => Some(if declared.is_empty() {
                format!(
                    "add `)` to close the {noun}, write `;` after it, move the {before} before the `let`, and initialize the variable with a value such as `0`"
                )
            } else {
                format!(
                    "add `)` to close the {noun}, write `;` after it, move the {before} before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                )
            }),
            ConstraintOrigin::ReturnValue if !declared.is_empty() => Some(format!(
                "add `)` to close the {noun}, write `;` after it, move the {call} before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
            )),
            ConstraintOrigin::Assignment if !declared.is_empty() => Some(format!(
                "add `)` to close the {noun}, write `;` after it, move the {call} before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
            )),
            ConstraintOrigin::Operand if !declared.is_empty() => Some(format!(
                "add `)` to close the {noun}, write `;` after it, move the {call} before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
            )),
            _ => None,
        }
    }

    /// The first argument already given whose literal type differs from the
    /// declared parameter type, with the declared type: a completion that
    /// closes the list would otherwise leave E1101.
    fn mismatched_argument(&self, given: usize) -> Option<(usize, HType)> {
        let frame = self.calls.last()?;
        let sig = self.declared.get(&frame.callee)?;
        for (index, ty) in sig.params.iter().take(given).enumerate() {
            let Some(Some(actual)) = frame.arg_types.get(index) else {
                continue;
            };
            let expected = match ty {
                Type::Int => HType::Int,
                Type::Bool => HType::Bool,
            };
            if *actual != expected {
                return Some((index, expected));
            }
        }
        None
    }

    /// The first operator-operand mismatch among the arguments parsed so far,
    /// with the argument index and the type the operator requires.
    fn operand_mismatch_in_argument(&self) -> Option<(usize, HType)> {
        let frame = self.calls.last()?;
        for (index, mismatch) in frame.arg_operand_mismatches.iter().enumerate() {
            if let Some((_, required)) = mismatch {
                return Some((index, *required));
            }
        }
        frame
            .arg_operand_mismatch
            .map(|(_, required)| (frame.arg_operand_mismatches.len(), required))
    }

    /// The end-of-file help for a call cut off right after its opening `(`:
    /// a zero-parameter callee closes the list, a declared callee names the
    /// remaining arguments, and an unknown callee keeps the expression
    /// request.
    fn eof_empty_argument_list_help(&self, callee: &str) -> String {
        if callee == "print" {
            return self.eof_help("`)`", "write an expression", &[]);
        }
        let Some(sig) = self.declared.get(callee) else {
            return self.eof_help("`)`", "write an expression", &[]);
        };
        if sig.params.is_empty() {
            return self.eof_help_with_outer(
                "`)`",
                "add `)` to close the argument list, because the call takes no arguments",
            );
        }
        // The declared callee names every parameter it still needs; the
        // first one takes no leading comma because no argument is written.
        let mut missing = Vec::new();
        for ty in &sig.params {
            missing.push(match ty {
                Type::Int => "0",
                Type::Bool => "false",
            });
        }
        let base = format!(
            "add `{}` for the parameter{} and `)` to close the argument list",
            missing.join(", "),
            if missing.len() > 1 { "s" } else { "" }
        );
        self.eof_help_with_outer("`)`", &base)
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
                if self.in_return_value() && (!self.function_returns_value || self.function_is_main)
                {
                    return self.eof_help(
                        "`)`",
                        "add `)` to close the `print` call, write `;` after it, move the `print` before the `return`, and write `return;` without a value",
                        &[],
                    );
                }
                self.eof_help("`)`", "add `)` to close the argument list", &[])
            }
            Some(name) => match self.declared.get(name).cloned() {
                Some(sig)
                    if sig.returns.is_none()
                        && self.calls.len() == 1
                        && self.condition_base().is_none()
                        && given <= sig.params.len() =>
                {
                    let mut parts = Vec::new();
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
                        missing.push(match ty {
                            Type::Int => "0",
                            Type::Bool => "false",
                        });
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
                    let unit_step = self.unit_call_value_step(false).or_else(|| {
                        if self.in_return_value()
                            && (!self.function_returns_value || self.function_is_main)
                        {
                            Some("add `)` to close the call, write `;` after it, move the call before the `return`, and write `return;` without a value".to_string())
                        } else {
                            None
                        }
                    });
                    match unit_step {
                        Some(step) => {
                            let suffix = format!("{mismatch}{args}{step}");
                            let suffix = if args.is_empty() {
                                suffix
                            } else {
                                suffix.replacen(
                                    "add `)` to close the call",
                                    "`)` to close the call",
                                    1,
                                )
                            };
                            self.eof_help("`)`", &suffix, &[])
                        }
                        None => self.eof_help(
                            "`)`",
                            &format!("{mismatch}{args}add `)` to close the argument list"),
                            &[],
                        ),
                    }
                }
                Some(sig)
                    if sig.returns.is_none()
                        && self.calls.len() >= 2
                        && self.condition_base().is_none() =>
                {
                    // A unit call feeding another call's argument cannot
                    // stay a value: it moves to a statement before the
                    // enclosing call, which then takes a value of its
                    // parameter type.
                    let mut missing = Vec::new();
                    for ty in sig.params.iter().skip(given) {
                        missing.push(match ty {
                            Type::Int => "0",
                            Type::Bool => "false",
                        });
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
                    let suffix = format!(
                        "{close} to close the call, write `;` after it, move the call before the enclosing call, and {}",
                        self.enclosing_slot_value()
                    );
                    self.eof_help_with_outer("`)`", &suffix)
                }
                Some(sig) if given > sig.params.len() => {
                    let mut base =
                        "remove the extra argument and add `)` to close the argument list"
                            .to_string();
                    // A unit callee in a `return` value of a unit or `main`
                    // function still needs the move to a statement and
                    // `return;` (review33 P2-08).
                    if sig.returns.is_none()
                        && self.calls.len() == 1
                        && self.condition_base().is_none()
                        && self.in_return_value()
                    {
                        if self.function_returns_value && !self.function_is_main {
                            let (declared, sample) = match self.function_return_type {
                                Some(Type::Int) => ("Int", "0"),
                                Some(Type::Bool) => ("Bool", "false"),
                                None => ("", ""),
                            };
                            base.push_str(&format!(
                                ", write `;` after it, move the call before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                            ));
                        } else {
                            base.push_str(
                                ", write `;` after it, move the call before the `return`, and write `return;` without a value",
                            );
                        }
                    }
                    self.eof_help_with_outer("`)`", &base)
                }
                Some(sig) => {
                    let mut parts = Vec::new();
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
                            missing.push(match ty {
                                Type::Int => "0",
                                Type::Bool => "false",
                            });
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
                    self.eof_help_with_outer("`)`", &base)
                }
                None => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
            },
            None => self.eof_help_with_outer("`)`", "add `)` to close the argument list"),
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
    fn condition_steps(&self) -> (Option<&'static str>, Option<&'static str>) {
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
                Some(HType::Int) => Some(COMPARE_CONDITION_STEP),
                Some(HType::Unit) => Some(MOVE_CALL_STEP),
                _ => None,
            };
            return (None, condition);
        }
        let mut local = None;
        if let Some(frame) = self.calls.last() {
            match CallStep::of(frame) {
                CallStep::Compare(operand) => {
                    local = Some(if operand {
                        COMPARE_OPERAND_STEP
                    } else {
                        COMPARE_CALL_STEP
                    });
                }
                CallStep::Replace(text) => local = Some(text),
                CallStep::MoveCall => return (Some(MOVE_CALL_STEP), None),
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
            Some(HType::Int) => Some(compare),
            Some(HType::Unit) if self.calls.first().is_some_and(|f| f.callee == "print") => {
                Some(MOVE_PRINT_STEP)
            }
            Some(HType::Unit) => Some(MOVE_CALL_STEP),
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
    /// innermost argument list closes, and any condition result step after
    /// them. The `)` each named enclosing call will close is dropped from
    /// the owed list.
    fn eof_help_with_outer(&self, what: &str, suffix: &str) -> String {
        let (local_step, condition_step) = self.condition_steps();
        let local_step = local_step.or_else(|| {
            // Outside a condition the innermost call's own position still
            // decides: an `Int` result in a `Bool` slot is compared, a
            // `Bool` result in an `Int` slot is replaced.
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
        let local = local_step
            .map(|step| format!(", {step}"))
            .unwrap_or_default();
        // An enclosing operator whose result cannot satisfy the position
        // around it names the replacement: a comparison in an `Int` slot or
        // an arithmetic expression in a `Bool` slot. Inside a condition the
        // condition step already names that edit, so it is added only
        // outside one.
        let operator_replacement = if self.condition_base().is_none() {
            self.enclosing_result_replacement()
        } else {
            None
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
        let local_moves = local_step == Some(MOVE_CALL_STEP);
        let (tail, named_parens, tail_terminal) = self.enclosing_argument_tail();
        let tail = if local_moves { String::new() } else { tail };
        if local_moves || tail_terminal {
            // A moved call leaves the condition to be replaced, so the
            // frames further out are discarded with it: only the closers
            // outside the condition (and the condition block itself) stay
            // owed, and no condition-level step follows.
            if let Some(block) = self.condition_base() {
                return self.eof_help_for(
                    &self.open_closers[..block],
                    what,
                    &format!("{suffix}{local}{tail}"),
                    &[Closer::Block],
                );
            }
        }
        // A move anywhere in the chain replaces the condition, so no
        // condition-level step follows it.
        let condition = if local_moves || tail_terminal {
            String::new()
        } else {
            condition_step
                .map(|step| format!(", {step}"))
                .unwrap_or_default()
        };
        if tail.is_empty() {
            self.eof_help_for_accounted(
                &self.open_closers,
                what,
                &format!("{suffix}{local}{operator}{condition}"),
                &[],
                operator_parens,
            )
        } else {
            self.eof_help_for_accounted(
                &self.open_closers,
                what,
                &format!("{suffix}{local}{tail}{operator}{condition}"),
                &[],
                named_parens + operator_parens,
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
                        // its replacement before the list closes.
                        if !is_print
                            && let Some((index, required)) = self.operand_mismatch_in_argument()
                        {
                            let (name, sample) = match required {
                                HType::Bool => ("Bool", "false"),
                                _ => ("Int", "0"),
                            };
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
                            && let Some((index, expected)) = self.mismatched_argument(args.len())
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
                        let local = local_step
                            .map(|step| format!(", {step}"))
                            .unwrap_or_default();
                        // An enclosing operator whose result conflicts with
                        // the value position around it names the replacement,
                        // as the non-trailing path does.
                        let operator_replacement = if self.condition_base().is_none() {
                            self.enclosing_result_replacement()
                        } else {
                            None
                        };
                        let operator = operator_replacement
                            .as_ref()
                            .map(|(replacement, _)| format!(", then {replacement}"))
                            .unwrap_or_default();
                        let operator_parens = operator_replacement
                            .as_ref()
                            .map(|(_, parens)| *parens)
                            .unwrap_or(0);
                        let condition = if local_step == Some(MOVE_CALL_STEP) {
                            String::new()
                        } else {
                            condition_step
                                .map(|step| format!(", {step}"))
                                .unwrap_or_default()
                        };
                        // A trailing comma closes the current call before
                        // naming the enclosing calls' remaining parameters
                        // and the condition steps, so the completion stays in
                        // the order the source must be written.
                        let (tail, outer_named, tail_terminal) = self.enclosing_argument_tail();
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
                        let current_named = if nested_print || value_print_step.is_some() {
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
