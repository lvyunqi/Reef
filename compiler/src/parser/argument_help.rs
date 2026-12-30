//! Completion help for argument lists and nested calls.
//!
//! These helpers describe the remaining parameters and closers of nested
//! calls, the position step a call needs in a condition or value position,
//! and the argument type and operand mismatches a completion can name. They
//! live in a child module so `arguments.rs` stays focused on parsing.

use super::*;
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

/// Which statement-move steps a trailing-comma completion applied.
#[derive(Clone, Copy)]
struct TrailingCommaMoves {
    condition_is_print: bool,
    nested_print: bool,
    value_print: bool,
    nested_unit: bool,
    /// Whether the appended steps already name replacing the whole enclosing
    /// expression with a value.
    names_replacement: bool,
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

/// The chain steps one trailing-comma completion reads after its argument
/// and move fixes.
struct TrailingChain {
    local_step: Option<StepClause>,
    condition_step: Option<StepClause>,
    tail: String,
    outer_named: usize,
    tail_terminal: bool,
    operator_replacement: Option<(String, usize)>,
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
            Some(ty @ (Type::Record(..) | Type::Option(..))) => self.type_sample(ty),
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

    /// The shared walk over the enclosing call frames, innermost first: each
    /// frame's remaining parameters and its closing `)`, the parenthesised
    /// groups between frames, and the position step each frame needs inside a
    /// condition. `skip_innermost` leaves the innermost call frame out (its
    /// own argument list is the one being closed); `named` is the group
    /// closer the calling message names, which counts the groups inside a
    /// frame whose argument list contains it.
    fn enclosing_chain_tail(&self, skip_innermost: bool, named: Option<usize>) -> ChainTail {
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
            Some(HType::Variant(variant)) => (variant.name, variant.sample),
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
    fn unit_call_step(&self, is_print: bool) -> Option<UnitCallStep> {
        self.unit_call_value_step(is_print)
            .or_else(|| self.unit_call_return_step(is_print))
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

    /// The completion for a `print` keyword cut off before its `(` in a
    /// statement position: `print()` is a legal statement (REQ-060), so the
    /// missing `()` and the owed closers are the whole edit. A value
    /// position keeps its move step and stays prose-only, and so does a
    /// completion whose statement-like marker is not directly below the
    /// missing text (for example a parenthesised `print`).
    fn print_keyword_plain_help(&self) -> (String, Option<RepairAction>) {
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

    /// The completion for a `print(` cut off right after its opening `(`
    /// in a single call frame outside a condition, with the append action
    /// when closing the list completes the statement: `print()` is already
    /// a legal statement (REQ-060), so the missing `)` and the owed closers
    /// are the whole edit. A value position keeps its move step and stays
    /// prose-only, and so does a completion the shared tail logic refuses to
    /// append (a value-returning function body still owes its tail value).
    fn print_empty_list_help(&self) -> (String, Option<RepairAction>) {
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

    /// The end-of-file help for a unit callee's argument list cut off
    /// after `given` arguments in a single call frame: argument fixes, the
    /// remaining parameters and the move step when the call sits in a
    /// value position.
    fn eof_unit_argument_list_help(&self, sig: &FunctionSig, given: usize) -> String {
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
    fn unit_callee_argument_list_help(&self, sig: &FunctionSig, given: usize) -> String {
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
    fn overfull_argument_list_help(&self, sig: &FunctionSig) -> String {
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
    fn declared_argument_list_help(&self, sig: &FunctionSig, given: usize) -> String {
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
    fn condition_steps(&self) -> (Option<StepClause>, Option<StepClause>) {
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
        if let Some(ty @ (Type::Record(..) | Type::Option(..))) = param_ty {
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

    /// The innermost call's own position step outside a condition: an `Int`
    /// result in a `Bool` slot is compared, a `Bool` result in an `Int`
    /// slot is replaced. `None` when the call already fits or produces no
    /// step this completion names.
    fn innermost_call_step(&self) -> Option<StepClause> {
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

    /// The step the innermost call's own position needs: the condition step
    /// when the call sits in a condition, otherwise the call's own position
    /// outside one (an `Int` result in a `Bool` slot is compared, a `Bool`
    /// result in an `Int` slot is replaced). `None` when an enclosing call
    /// frame is replaced as a whole, because that replacement discards the
    /// expression the inner step would repair.
    fn enclosing_local_step(&self, condition_local: Option<StepClause>) -> Option<StepClause> {
        if self.replaced_enclosing_call().is_some() {
            return None;
        }
        condition_local.or_else(|| self.innermost_call_step())
    }

    /// `eof_help_with_outer` together with the append action its sentence
    /// describes, when the completion is a plain closing-delimiter append and
    /// no step clause was added: a named closer the suffix itself writes, plus
    /// only owed closing delimiters. Any step (a comparison, a move to a
    /// statement, a replacement, a condition fix) makes the append alone
    /// insufficient, so the action is dropped then.
    fn eof_help_with_outer_repair(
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

    /// The final sentence of an enclosing-argument completion, its accounted
    /// `)` count and whether any step was named. Under M2 a value-returning
    /// call completed as a statement cannot have its result discarded, so
    /// the consuming step is added when no other step applies and the append
    /// action is withheld.
    #[allow(clippy::too_many_arguments)]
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
    fn m2_discarded_statement_step(&self) -> Option<String> {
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
    fn append_completes_statement(&self) -> bool {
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
    pub(super) fn eof_trailing_comma_help(&self, args_len: usize) -> String {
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
