//! Completion help for argument lists and nested calls.
//!
//! These helpers describe the remaining parameters and closers of nested
//! calls, the position step a call needs in a condition or value position,
//! and the argument type and operand mismatches a completion can name. They
//! live in a child module so `arguments.rs` stays focused on parsing.

use super::*;

#[path = "argument_help/arguments.rs"]
mod arguments;
#[path = "argument_help/comma.rs"]
mod comma;
#[path = "argument_help/frames.rs"]
mod frames;
use crate::diag::RepairAction;

pub(super) const COMPARE_CALL_STEP: &str =
    "then compare the call's result with an `Int` value (such as `== 0`)";
pub(super) const COMPARE_OPERAND_STEP: &str = "then compare the call's result with an `Int` value and put the comparison in parentheses (such as `(n(...) == 0)`)";
pub(super) const COMPARE_CONDITION_STEP: &str =
    "then compare the condition with an `Int` value (such as `== 0`)";
pub(super) const MOVE_CALL_STEP: &str = "write `;` and move the call before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";
pub(super) const MOVE_PRINT_STEP: &str = "write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`";

/// The step one call's own result needs inside a condition to fit the
/// position around it.
#[derive(Clone, Copy)]
pub(super) enum CallStep {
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
    pub(super) fn of(frame: &CallFrame) -> Self {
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

/// A unit call's move-to-statement step: the closing clause that names the
/// missing `)` without its verb, the rest of the sentence, and whether the
/// step names replacing the enclosing expression with a value. A caller
/// whose prefix already wrote `add ` shares that verb instead of editing
/// the rendered sentence.
struct UnitCallStep {
    close: String,
    rest: String,
    names_replacement: bool,
}

impl UnitCallStep {
    fn new(close: String, rest: String, names_replacement: bool) -> Self {
        Self {
            close,
            rest,
            names_replacement,
        }
    }

    /// The whole step; `add` puts `add ` before the closing clause, and a
    /// caller whose prefix already wrote it passes `false`.
    fn sentence(&self, add: bool) -> String {
        if add {
            format!("add {}, {}", self.close, self.rest)
        } else {
            format!("{}, {}", self.close, self.rest)
        }
    }

    /// The step after the closing clause, for a caller that already names
    /// closing the call.
    fn remainder(&self) -> &str {
        &self.rest
    }
}

/// The text and accounting an enclosing call chain produces.
struct ChainTail {
    /// The joined completion steps, innermost frame first.
    text: String,
    /// How many `)` closers the text already names.
    named_parens: usize,
    /// Whether a moved call ends the chain.
    terminal: bool,
}

/// One enclosing frame's position step: the text it appends, whether it ends
/// the chain (a moved condition call replaces the rest), and whether it stops
/// further steps from being named.
#[derive(Default)]
struct FrameStep {
    text: String,
    terminal: bool,
    closes_steps: bool,
}

/// One step clause a completion adds: the sentence it renders and whether it
/// is the move-to-statement step. A moving clause discards the enclosing
/// frames and replaces the condition, so the callers read the flag instead of
/// matching the rendered sentence.
#[derive(Clone, Copy)]
struct StepClause {
    text: &'static str,
    moves_call: bool,
}

impl StepClause {
    /// A step that compares or replaces the call's result.
    fn plain(text: &'static str) -> Self {
        Self {
            text,
            moves_call: false,
        }
    }

    /// The step that moves the call to a statement before the condition.
    fn move_call() -> Self {
        Self {
            text: MOVE_CALL_STEP,
            moves_call: true,
        }
    }
}

/// Whether a step clause is the move-to-statement step.
fn moves_call(step: Option<StepClause>) -> bool {
    step.is_some_and(|step| step.moves_call)
}

impl Parser<'_> {
    /// The typed samples for every argument still owed by a declared
    /// callee after `given` arguments, joined for one suggestion. Unknown
    /// callees and satisfied arities fall back to the next single sample.
    pub(super) fn remaining_argument_samples(&self, given: usize) -> String {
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
            .map(|ty| self.type_sample(*ty))
            .collect();
        samples.join(", ")
    }

    /// The parameter-type sample for the next argument of a declared
    /// callee, or `0` when the callee or its next parameter is unknown.
    pub(super) fn next_argument_sample(&self, given: usize) -> &'static str {
        let Some(callee) = self.current_callee() else {
            return "0";
        };
        match self
            .declared
            .get(callee)
            .and_then(|sig| sig.params.get(given))
            .copied()
        {
            Some(Type::Bool) => "false",
            Some(ty @ (Type::Record(..) | Type::Option(..) | Type::Result(..))) => {
                self.type_sample(ty)
            }
            _ => "0",
        }
    }

    /// How many parenthesised groups wrap the inner call inside the argument
    /// of the call that encloses it.
    pub(super) fn groups_between(&self, outer: usize, inner: usize) -> usize {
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
    /// call needs inside a condition. Returns the text, how many `)`
    /// closers it already names, whether a moved call ends the chain, and
    /// whether the text names replacing the whole enclosing expression.
    pub(super) fn enclosing_argument_tail(&self) -> (String, usize, bool, bool) {
        if self.calls.len() < 2 {
            return (String::new(), 0, false, false);
        }
        let tail = self.enclosing_chain_tail(true, None);
        let mut out = tail.text;
        let mut names_replacement = false;
        // A unit call enclosing the chain sits in a value position, so after
        // its own `)` the value position still needs the move and a value.
        if !tail.terminal
            && let Some((step, replacement)) = self.outer_unit_call_step()
        {
            out.push_str(&format!(", {step}"));
            names_replacement = replacement;
        }
        (out, tail.named_parens, tail.terminal, names_replacement)
    }

    /// The replacement step of an enclosing call frame (not the innermost
    /// one) whose result cannot fit the position around it, when one exists.
    /// Steps inside such a frame are moot: the whole call is replaced.
    pub(super) fn replaced_enclosing_call(&self) -> Option<&'static str> {
        let frames = self.calls.len();
        if frames < 2 {
            return None;
        }
        (0..frames - 1).find_map(|k| match CallStep::of(&self.calls[k]) {
            CallStep::Replace(text) => Some(text),
            _ => None,
        })
    }

    /// The move-to-statement step for the outermost enclosing call when that
    /// call produces no value and sits in a `let`, assignment, `return` or
    /// operand position (not a condition and not another call's argument).
    pub(super) fn outer_unit_call_step(&self) -> Option<(String, bool)> {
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
        // An operator whose own result conflicts with the position around
        // it is replaced as a whole, so the value named is the outer
        // position's type, not the operand's.
        if constraint.origin == ConstraintOrigin::Operand
            && let Some(outer) = self.enclosing_result_requirement()
        {
            let (declared, sample) = match outer {
                HType::Bool => ("Bool", "true"),
                _ => ("Int", "0"),
            };
            return Some((
                format!(
                    "write `;` after it, move the call before the statement, and replace the expression with a value of type `{declared}` (such as `{sample}`)"
                ),
                true,
            ));
        }
        let (declared, sample) = match constraint.required {
            Some(HType::Int) => ("Int", "0"),
            Some(HType::Bool) => ("Bool", "false"),
            _ => ("", ""),
        };
        match constraint.origin {
            ConstraintOrigin::LetInit => Some((
                if declared.is_empty() {
                    "write `;` after it, move the call before the `let`, and initialize the variable with a value such as `0`".to_string()
                } else {
                    format!(
                        "write `;` after it, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                    )
                },
                false,
            )),
            ConstraintOrigin::ReturnValue if !declared.is_empty() => Some((
                format!(
                    "write `;` after it, move the call before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                ),
                false,
            )),
            ConstraintOrigin::Assignment if !declared.is_empty() => Some((
                format!(
                    "write `;` after it, move the call before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
                ),
                false,
            )),
            ConstraintOrigin::Operand if !declared.is_empty() => Some((
                format!(
                    "write `;` after it, move the call before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
                ),
                false,
            )),
            _ => None,
        }
    }

    /// The move-to-statement step for a `print` that sits as the whole value
    /// of a `let` initializer, `return` value, assignment or operator
    /// operand (not a condition, not a call argument and not inside another
    /// call), with no enclosing call. The `opener` names the edit that gives
    /// the `print` its argument list: closing an open list or writing an
    /// empty `()` after a keyword cut off before it. The wording comes from
    /// the constraint's origin so a `return` value or assignment is not
    /// called a `let`.
    pub(super) fn print_move_step(&self, opener: &str) -> Option<String> {
        let step = self.enclosing_constraint().and_then(|constraint| {
            let typed = constraint.required.map(|required| match required {
                HType::Int => ("Int", "0"),
                HType::Bool => ("Bool", "false"),
                HType::Unit => ("", ""),
                HType::Record(record) => (record.name, record.sample),
                HType::Variant(variant) => (variant.name, variant.sample),
            });
            match (typed, constraint.origin) {
                (Some((declared, sample)), ConstraintOrigin::ReturnValue) => Some(format!(
                    "write `;` after it, move the `print` before the `return`, and return a value of type `{declared}` (such as `{sample}`)"
                )),
                (Some((declared, sample)), ConstraintOrigin::Assignment) => Some(format!(
                    "write `;` after it, move the `print` before the assignment, and assign a value of type `{declared}` (such as `{sample}`)"
                )),
                (Some((declared, sample)), ConstraintOrigin::LetInit) => Some(format!(
                    "write `;` after it, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                )),
                (Some((declared, sample)), ConstraintOrigin::Operand) => {
                    if let Some(outer) = self.enclosing_result_requirement() {
                        let (name, outer_sample) = match outer {
                            HType::Bool => ("Bool", "true"),
                            _ => ("Int", "0"),
                        };
                        Some(format!(
                            "write `;` after it, move the `print` before the statement, and replace the expression with a value of type `{name}` (such as `{outer_sample}`)"
                        ))
                    } else {
                        Some(format!(
                            "write `;` after it, move the `print` before the statement, and write an expression of type `{declared}` (such as `{sample}`) instead"
                        ))
                    }
                }
                (Some((declared, sample)), ConstraintOrigin::Argument) => Some(format!(
                    "write `;` after it, move the `print` before the call, and pass a value of type `{declared}` (such as `{sample}`) instead"
                )),
                (None, ConstraintOrigin::LetInit) => Some(
                    "write `;` after it, move the `print` before the `let`, and initialize the variable with a value such as `0`".to_string(),
                ),
                _ => None,
            }
        });
        let step = step.or_else(|| {
            // A `print` in the value of a `return` from a function that
            // returns no value: the statement moves before the `return`,
            // which itself loses the value.
            if self.in_return_value() && (!self.function_returns_value || self.function_is_main) {
                Some(
                    "write `;` after it, move the `print` before the `return`, and write `return;` without a value".to_string(),
                )
            } else {
                None
            }
        });
        step.map(|step| format!("{opener}, {step}"))
    }

    /// Whether the innermost open construct is a `return` value.
    pub(super) fn in_return_value(&self) -> bool {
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
    pub(super) fn enclosing_group_tail(&self, named: usize) -> (String, usize, bool) {
        if self.calls.is_empty() {
            return (String::new(), 0, false);
        }
        let tail = self.enclosing_chain_tail(false, Some(named));
        (tail.text, tail.named_parens, tail.terminal)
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
    pub(super) fn eof_group_call_help(&self, lead: &str) -> Option<String> {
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
                Expected::naming(
                    "`)` to close the parenthesised expression",
                    NamedCloser::Paren,
                ),
                &suffix,
                &[Closer::Block],
            ));
        }
        Some(self.eof_help_for_accounted(
            &self.open_closers,
            Expected::naming(
                "`)` to close the parenthesised expression",
                NamedCloser::Paren,
            ),
            &suffix,
            &[],
            named_parens,
        ))
    }

    /// The sample value for a required slot type, or `0` when unknown.
    pub(super) fn slot_sample(ty: Option<HType>) -> &'static str {
        match ty {
            Some(HType::Bool) => "false",
            _ => "0",
        }
    }

    /// The first argument already given whose literal type differs from the
    /// declared parameter type, with the declared type: a completion that
    /// closes the list would otherwise leave E1101.
    pub(super) fn mismatched_argument(&self, given: usize) -> Option<(usize, HType)> {
        let frame = self.calls.last()?;
        let sig = self.declared.get(&frame.callee)?;
        for (index, ty) in sig.params.iter().take(given).enumerate() {
            let Some(Some(actual)) = frame.arg_types.get(index) else {
                continue;
            };
            let Some(expected) = self.hint_type(*ty) else {
                continue;
            };
            if *actual != expected {
                return Some((index, expected));
            }
        }
        None
    }

    /// The type to name when replacing the whole argument at `index` in the
    /// current callee: its declared parameter type when the slot exists,
    /// or `fallback` (the operator's operand type) when it does not.
    /// Replacing the whole argument with the operand type is wrong when the
    /// operator's requirement differs from the parameter (a `Bool` parameter
    /// compared with an `Int` operand), because the replacement is then
    /// rejected again for the parameter.
    pub(super) fn argument_replacement_type(&self, index: usize, fallback: HType) -> HType {
        let Some(frame) = self.calls.last() else {
            return fallback;
        };
        let Some(sig) = self.declared.get(&frame.callee) else {
            return fallback;
        };
        sig.params
            .get(index)
            .and_then(|ty| self.hint_type(*ty))
            .unwrap_or(fallback)
    }

    /// The first operator-operand mismatch among the arguments parsed so far,
    /// with the argument index and the type the operator requires.
    pub(super) fn operand_mismatch_in_argument(&self) -> Option<(usize, HType)> {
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

    /// The end-of-file help for `print` cut off right after its keyword,
    /// before its `(`. A standalone statement only writes `()`; a condition
    /// names the move and the comparison; a value position names the move
    /// and the value; and inside another call's argument list the `print`
    /// moves before the call and the slot takes its value. The append action
    /// is returned only by the standalone statement branch, when `()` plus
    /// the owed closers complete the statement.
    pub(super) fn eof_print_keyword_help(&mut self) -> (String, Option<RepairAction>) {
        if self.calls.is_empty() {
            if let Some(block) = self.condition_base() {
                return (
                    self.eof_help_for(
                        &self.open_closers[..block],
                        Expected::plain("`{` to start a block"),
                        "write `()` after `print`, write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                        &[Closer::Block],
                    ),
                    None,
                );
            }
            return self.print_keyword_plain_help();
        }
        // A `print` inside another call's argument list cannot stay a value:
        // push a synthetic frame for the cut-off `print` so the enclosing-call
        // completion counts the open list and its remaining parameters exactly
        // as it does for `print(...`, then drop the frame.
        let outer = self.enclosing_requirement();
        let outer_is_operand = self
            .enclosing_constraint()
            .is_some_and(|constraint| constraint.origin == ConstraintOrigin::Operand);
        let paren_index = self.open_closers.len();
        self.calls.push(CallFrame {
            callee: "print".to_string(),
            argument_index: None,
            result: Some(HType::Unit),
            outer,
            outer_is_operand,
            paren_index,
            arg_types: Vec::new(),
            arg_operand_mismatches: Vec::new(),
            arg_operand_mismatch: None,
        });
        let help = self.print_list_help(
            Expected::plain("(` after `print`"),
            "write `()` after `print`",
            "write `()` after `print` to give an empty argument list",
        );
        self.calls.pop();
        (help, None)
    }

    /// The completion for a `print` whose argument list is cut off at end of
    /// file. `what` names the closer the message itself supplies, `opener`
    /// names the edit that finishes the list and `plain` is the fallback when
    /// no value-position step applies. When the `print` sits in
    /// another call's argument list, the `print(...)` itself moves to a
    /// statement (E1111) and the enclosing slot takes a value of its parameter
    /// type; in a value position the move to a statement and the value the
    /// position needs are named from the constraint's origin.
    pub(super) fn print_list_help(&self, what: Expected, opener: &str, plain: &str) -> String {
        if self.calls.len() >= 2 {
            let destination = if self.condition_base().is_some() {
                "condition"
            } else {
                "enclosing call"
            };
            let suffix = format!(
                "{opener}, move the `print(...)` statement before the {destination}, and {}",
                self.enclosing_slot_value()
            );
            return self.eof_help_with_outer(what, &suffix, false);
        }
        if let Some(suffix) = self.print_move_step(opener) {
            return self.eof_help(what, &suffix, &[]);
        }
        self.eof_help(what, plain, &[])
    }

    /// The end-of-file help for a call cut off right after its opening `(`:
    /// a zero-parameter callee closes the list, a declared callee names the
    /// remaining arguments, and an unknown callee keeps the expression
    /// request. The append action is returned only by the zero-parameter and
    /// `print` branches (a statement-position `print(` closes into the legal
    /// `print()`), and only when its whole completion is the named `)` plus
    /// plain closers: a call that owes a parameter, or one that needs a
    /// position step, stays prose-only because an append alone would not make
    /// it legal.
    pub(super) fn eof_empty_argument_list_help(
        &self,
        callee: &str,
    ) -> (String, Option<RepairAction>) {
        if callee == "print" {
            // `print` takes no required argument, so closing the list is
            // already a valid `print()` statement; in a value position or
            // inside another call the shared completion still names the
            // move to a statement and the value the position needs.
            if self.condition_base().is_none() && self.calls.len() == 1 {
                return self.print_empty_list_help();
            }
            return (self.eof_argument_list_help(0), None);
        }
        let Some(sig) = self.declared.get(callee) else {
            return (
                self.eof_help(
                    Expected::naming("`)`", NamedCloser::Paren),
                    "write an expression",
                    &[],
                ),
                None,
            );
        };
        if sig.params.is_empty() {
            // The whole completion is the missing `)` plus the closers the
            // open blocks still owe, so the diagnostic also records that
            // append.
            return self.eof_help_with_outer_repair(
                Expected::naming("`)`", NamedCloser::Paren),
                "add `)` to close the argument list, because the call takes no arguments",
                false,
            );
        }
        // The declared callee names every parameter it still needs; the
        // first one takes no leading comma because no argument is written.
        let mut missing = Vec::new();
        for ty in &sig.params {
            missing.push(self.type_sample(*ty));
        }
        let base = format!(
            "add `{}` for the parameter{} and `)` to close the argument list",
            missing.join(", "),
            if missing.len() > 1 { "s" } else { "" }
        );
        (
            self.eof_help_with_outer(Expected::naming("`)`", NamedCloser::Paren), &base, false),
            None,
        )
    }

    /// The end-of-file help for an argument list cut off after an argument:
    /// arity-aware for a declared callee, condition-aware for `print` inside
    /// a condition, and a single sentence.
    pub(super) fn eof_argument_list_help(&self, given: usize) -> String {
        let callee = self.current_callee();
        if let Some(block) = self.condition_base()
            && callee == Some("print")
            && self.calls.len() == 1
        {
            return self.eof_help_for(
                &self.open_closers[..block],Expected::plain("`{` to start a block"),
                "add `)` to close the argument list, write `;` and move the `print` statement before the condition, then replace the condition with a `Bool` comparison such as `0 < 1`",
                &[Closer::Block],
            );
        }
        match callee {
            Some("print") => self.print_list_help(
                Expected::naming("`)`", NamedCloser::Paren),
                "add `)` to close the `print` call",
                "add `)` to close the argument list",
            ),
            Some(name) => match self.declared.get(name).cloned() {
                Some(sig)
                    if sig.returns.is_none()
                        && self.calls.len() == 1
                        && self.condition_base().is_none()
                        && given <= sig.params.len() =>
                {
                    self.eof_unit_argument_list_help(&sig, given)
                }
                Some(sig)
                    if sig.returns.is_none()
                        && self.calls.len() >= 2
                        && self.condition_base().is_none() =>
                {
                    self.unit_callee_argument_list_help(&sig, given)
                }
                Some(sig) if given > sig.params.len() => self.overfull_argument_list_help(&sig),
                Some(sig) => self.declared_argument_list_help(&sig, given),
                None => self.eof_help_with_outer(
                    Expected::naming("`)`", NamedCloser::Paren),
                    "add `)` to close the argument list",
                    false,
                ),
            },
            None => self.eof_help_with_outer(
                Expected::naming("`)`", NamedCloser::Paren),
                "add `)` to close the argument list",
                false,
            ),
        }
    }

    /// The value the slot of the call at `frame` needs when the call
    /// inside it moves to a statement, naming the type when it is declared.
    pub(super) fn slot_value_of(&self, frame: usize) -> String {
        let index = self.calls.get(frame).and_then(|frame| frame.argument_index);
        let name = self.calls.get(frame).map(|frame| frame.callee.as_str());
        let param_ty = match (name, index) {
            (Some(name), Some(index)) => self
                .declared
                .get(name)
                .and_then(|sig| sig.params.get(index))
                .copied(),
            _ => None,
        };
        if let Some(ty @ (Type::Record(..) | Type::Option(..) | Type::Result(..))) = param_ty {
            return format!(
                "pass a value of type `{}` such as `{}` instead",
                ty.name(),
                self.type_sample(ty)
            );
        }
        let slot = match (name, index) {
            (Some(name), Some(index)) => self
                .declared
                .get(name)
                .and_then(|sig| sig.params.get(index))
                .and_then(|ty| self.hint_type(*ty)),
            _ => None,
        };
        match slot {
            Some(HType::Bool) => "pass a value of type `Bool` such as `false` instead".to_string(),
            _ => format!("pass a value such as `{}` instead", Self::slot_sample(slot)),
        }
    }

    /// The value the enclosing call's parameter slot needs when the inner
    /// `print` moves to a statement, naming the type when it is declared.
    pub(super) fn enclosing_slot_value(&self) -> String {
        let frames = self.calls.len();
        self.slot_value_of(frames.saturating_sub(2))
    }

    /// `eof_help` plus the parameters the enclosing calls still owe once the
    /// innermost argument list closes, and any condition result step after
    /// them. The `)` each named enclosing call will close is dropped from
    /// the owed list.
    pub(super) fn eof_help_with_outer(
        &self,
        what: Expected,
        suffix: &str,
        suffix_names_replacement: bool,
    ) -> String {
        self.eof_help_with_outer_repair(what, suffix, suffix_names_replacement)
            .0
    }

    /// Whether the program's declaration-level checks would pass after the
    /// append: the pre-scan found no declaration error, exactly one top-level
    /// `main` was scanned, and its header carries no parameters and no return
    /// type. The checker reports E1003 (duplicate function or `print`
    /// declaration), E1004 (duplicate parameter), E1005 (no `main`), E1006
    /// (illegal `main` signature) and E0205 (too many parameters) before it
    /// looks at any body, so an appended statement in another function cannot
    /// make such a program legal.
    pub(super) fn program_declares_legal_main(&self) -> bool {
        if !self.declarations_ok || self.main_declarations != 1 {
            return false;
        }
        self.declared
            .get("main")
            .is_some_and(|sig| sig.params.is_empty() && sig.returns.is_none())
    }
}
