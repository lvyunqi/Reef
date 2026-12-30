//! End-of-file completion help for the parser.
//!
//! These methods read the parser's still-open closers, constraint stack,
//! enclosing operators and call frames to name a completion that leaves a
//! legal program. They live in a child module so `mod.rs` stays focused on
//! parsing.

use super::*;
use crate::diag::RepairAction;

/// Moves a lowercase-cased sentence directly after a replacement prefix:
/// the first character of `sentence` is lowercased and appended to
/// `prefix`, keeping the rest as written. Used where a diagnostic's help
/// leads with a replacement clause and the position sentence follows it.
fn prefixed_sentence(prefix: &str, sentence: &str) -> String {
    let mut chars = sentence.chars();
    let first: String = chars
        .by_ref()
        .take(1)
        .flat_map(|c| c.to_lowercase())
        .collect();
    format!("{prefix}{first}{}", chars.as_str())
}

/// Accumulates the literal closing characters one end-of-file completion
/// asks for, in the order the help sentence lists them, so the same walk can
/// produce both the sentence and an equal `RepairAction::Append`. Once a
/// closer that is not a plain closing delimiter appears (a pending block, a
/// function body marker, a return or tail marker), the completion can no
/// longer be repaired by appending characters and the accumulator clears.
struct AppendRepair {
    append: Option<String>,
}

impl AppendRepair {
    /// Starts the accumulator: the message's own named closer is written by
    /// the suffix itself, so its character comes first; a message whose
    /// missing text starts with a literal lead (the `()` after `print`)
    /// starts with that lead instead; every condition that blocks a
    /// mechanical append clears the accumulator immediately.
    fn start(what: Expected, trusted: bool) -> Self {
        let named = match what.names {
            Some(NamedCloser::Brace) => Some('}'),
            Some(NamedCloser::Paren) => Some(')'),
            Some(NamedCloser::Semicolon) => Some(';'),
            None => None,
        };
        let append = if !trusted {
            None
        } else if let Some(lead) = what.lead {
            Some(lead.to_string())
        } else {
            named.map(|ch| ch.to_string())
        };
        Self { append }
    }

    /// Adds one owed closer in the order the sentence lists it.
    fn push(&mut self, closer: Closer) {
        let Some(append) = self.append.as_mut() else {
            return;
        };
        match closer {
            Closer::Brace => {
                if !append.is_empty() {
                    append.push(' ');
                }
                append.push('}');
            }
            Closer::Paren | Closer::GroupParen => append.push(')'),
            Closer::Semicolon | Closer::Stmt => append.push(';'),
            Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => {
                self.append = None;
            }
        }
    }

    /// The append action, when the whole completion was a mechanical append.
    fn finish(self) -> Option<RepairAction> {
        self.append.map(|text| RepairAction::Append { text })
    }

    /// The literal text that appends `lead` followed by every closer in
    /// `owed` (innermost first) under the same character rules as `push`,
    /// or `None` when an owed entry is not a plain closing delimiter. Used
    /// where the sentence's own suffix already names the innermost closer
    /// (a `let` initializer's `;`) and no named closer starts the
    /// accumulator, so the append action still comes from the same
    /// owed-closer walk that renders the sentence.
    fn closing_text(lead: &str, owed: &[Closer]) -> Option<String> {
        let mut repair = Self {
            append: Some(lead.to_string()),
        };
        for closer in owed {
            repair.push(*closer);
        }
        repair.append
    }
}

impl Parser<'_> {
    /// The help for a missing piece of syntax at the end of the file.
    ///
    /// At the end of the file there is no token to remove, so the help asks
    /// for the missing text and names the open blocks or parentheses that
    /// still need their closing tokens. The innermost
    /// closer that `what` itself names is not repeated in the owed list, but
    /// every other open closer is listed, including several of the same kind
    /// `print((1` owes two `)` and a `}`, and only the
    /// group's `)` is the one `what` asks for.
    ///
    /// The completion is centralized over the outstanding token stack, the
    /// illegal `main` signature flags and the enclosing function's return
    /// type: inside a value-returning function a
    /// completion that ends a statement still writes a tail value before
    /// the function body's own `}`, a pending block after a condition is
    /// written as `{ }`, and a started `main` parameter list or return type
    /// names the removal.
    pub(super) fn eof_help(
        &self,
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
    ) -> String {
        self.eof_help_for(&self.open_closers, what, ordinary_suffix, extra_owed)
    }

    /// `eof_help` together with the mechanical append edit its completion
    /// names: the help sentence and the action come from the same owed-closer
    /// and tail computation, so the edit cannot disagree with the sentence.
    pub(super) fn eof_help_with_repair(
        &self,
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
    ) -> (String, Option<RepairAction>) {
        self.eof_completion(&self.open_closers, what, ordinary_suffix, extra_owed, 0)
    }

    /// `eof_help` over an explicit slice of open closers, so a completion that
    /// replaces a whole construct (a condition, a group chain) can exclude the
    /// closers that construct itself opened.
    pub(super) fn eof_help_for(
        &self,
        open: &[Closer],
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
    ) -> String {
        self.eof_help_for_accounted(open, what, ordinary_suffix, extra_owed, 0)
    }

    /// `eof_help_for` with `accounted_parens` argument-list closers already
    /// named by the suffix text: each such `)` is dropped from the owed list
    /// so a nested completion never counts it twice.
    pub(super) fn eof_help_for_accounted(
        &self,
        open: &[Closer],
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
        accounted_parens: usize,
    ) -> String {
        self.eof_help_for_accounted_repair(
            open,
            what,
            ordinary_suffix,
            extra_owed,
            accounted_parens,
        )
        .0
    }

    /// `eof_help_for_accounted` together with the append action its sentence
    /// describes.
    pub(super) fn eof_help_for_accounted_repair(
        &self,
        open: &[Closer],
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
        accounted_parens: usize,
    ) -> (String, Option<RepairAction>) {
        self.eof_completion(open, what, ordinary_suffix, extra_owed, accounted_parens)
    }

    /// The shared completion computation: returns the help sentence and, when
    /// the sentence is only `write <missing> at the end of the file` followed
    /// by plain closing delimiters, an append action with those characters.
    /// `None` for completions that involve a replacement, a pending block, a
    /// tail value or an illegal `main` removal.
    fn eof_completion(
        &self,
        open: &[Closer],
        what: Expected,
        ordinary_suffix: &str,
        extra_owed: &[Closer],
        accounted_parens: usize,
    ) -> (String, Option<RepairAction>) {
        // A message that names a closer itself (such as "`}` to close the
        // block") accounts for exactly the innermost open closer of that
        // kind; every other open closer is still owed. A message that offers
        // two alternatives ("`;` after the statement or `}` to close the
        // block") does not say which one the reader picks, so the closer it
        // names stays in the owed list. Both facts come from `what` directly.
        let mut named: Option<usize> = None;
        if !what.alternative
            && let Some(names) = what.names
        {
            for (index, closer) in open.iter().enumerate().rev() {
                if closer.named() == Some(names) {
                    named = Some(index);
                    break;
                }
            }
        }
        let illegal_main = self.function_main_has_parameters || self.function_main_has_return_type;
        let (owed, tail) = self.completion_owed(open, named, extra_owed, accounted_parens);
        // An append is only offered when the declaration-level checks pass:
        // a program with no `main`, two declarations of it, or one with
        // parameters or a return type fails E1005/E1003/E1006 before any
        // body is looked at, so closing delimiters cannot complete it.
        let main_ok = self.program_declares_legal_main();
        // The append action mirrors the literal closer characters the help
        // sentence names: the message names one closer that the suffix writes
        // itself, and that closer is either absent from the open stack or the
        // innermost one (otherwise completing it would not close the innermost
        // delimiter last). Every remaining owed closer must then be a plain
        // delimiter, with no pending block, tail value or illegal `main`
        // removal.
        let named_is_innermost =
            named.is_none() || named.is_some_and(|index| index + 1 == open.len());
        let trusted = extra_owed.is_empty()
            && accounted_parens == 0
            && !tail
            && !illegal_main
            && main_ok
            && !what.alternative
            && named_is_innermost;
        let mut repair = AppendRepair::start(what, trusted);
        let parts = self.eof_closing_parts(owed, tail, illegal_main, &mut repair);
        let mut help = format!("{ordinary_suffix} at the end of the file");
        for (index, (closes_remaining, part)) in parts.iter().enumerate() {
            if index == 0 && *closes_remaining {
                help.push_str(", and ");
            } else {
                help.push_str(", then ");
            }
            help.push_str(part);
        }
        help.push('.');
        (help, repair.finish())
    }

    /// The closers still owed after the named closer and the accounted
    /// parentheses are removed, and whether the last owed brace was replaced
    /// by a tail value clause.
    fn completion_owed(
        &self,
        open: &[Closer],
        named: Option<usize>,
        extra_owed: &[Closer],
        accounted_parens: usize,
    ) -> (Vec<Closer>, bool) {
        let illegal_main = self.function_main_has_parameters || self.function_main_has_return_type;
        // A block-level tail expression at the function body's own level
        // supplies the function's value; one in a nested block is discarded
        // with that block, and a `return` inside a conditional branch does
        // not end every path.
        let top_level = self.function_block_depth <= 1;
        let has_tail_expr = top_level && open.contains(&Closer::TailExpr);
        let has_return = top_level && open.contains(&Closer::ReturnValue);
        // Inside a value-returning function body the last owed brace is the
        // function body's own `}`: a completion that ends a statement still
        // needs a tail value before it, so that brace is supplied by the tail
        // clause instead. A `return` expression and a block-level tail
        // expression already supply the function's value and keep the plain
        // closer.
        let mut accounted: Vec<usize> = Vec::new();
        let mut remaining = accounted_parens;
        for (index, closer) in open.iter().enumerate().rev() {
            if remaining == 0 {
                break;
            }
            if matches!(closer, Closer::Paren | Closer::GroupParen) && Some(index) != named {
                accounted.push(index);
                remaining -= 1;
            }
        }
        let mut owed: Vec<Closer> = extra_owed.to_vec();
        owed.extend(
            open.iter()
                .enumerate()
                .filter(|(index, _)| Some(*index) != named && !accounted.contains(index))
                .map(|(_, closer)| *closer)
                .rev(),
        );
        let mut tail = false;
        if self.function_returns_value
            && self.function_block_depth >= 1
            && !illegal_main
            && !has_return
            && !has_tail_expr
            && owed.last() == Some(&Closer::Brace)
            && open.first() == Some(&Closer::Brace)
        {
            owed.pop();
            tail = true;
        }
        (owed, tail)
    }

    /// Builds the trailing clauses of an end-of-file completion from its owed
    /// closers (innermost first), whether a tail value is owed and whether an
    /// illegal `main` signature must be removed, and feeds every closer to
    /// `repair` in the same order. Each clause carries whether it is the
    /// trailing-closers clause, so the connective reads a flag instead of the
    /// sentence.
    fn eof_closing_parts(
        &self,
        owed: Vec<Closer>,
        tail: bool,
        illegal_main: bool,
        repair: &mut AppendRepair,
    ) -> Vec<(bool, String)> {
        let mut parts: Vec<(bool, String)> = Vec::new();
        let mut closers: Vec<&'static str> = Vec::new();
        for entry in owed {
            match entry {
                Closer::Brace => closers.push("`}`"),
                Closer::Paren | Closer::GroupParen => closers.push("`)`"),
                Closer::Semicolon | Closer::Stmt => closers.push("`;`"),
                Closer::Block => {
                    if !closers.is_empty() {
                        parts.push((
                            true,
                            format!(
                                "close the remaining open blocks or parentheses with {}",
                                join_closers(&closers)
                            ),
                        ));
                        closers.clear();
                    }
                    parts.push((
                        false,
                        "write `{ }` for the block after the condition".to_string(),
                    ));
                }
                Closer::Body => {
                    if !closers.is_empty() {
                        parts.push((
                            true,
                            format!(
                                "close the remaining open blocks or parentheses with {}",
                                join_closers(&closers)
                            ),
                        ));
                        closers.clear();
                    }
                    parts.push((false, "write `{ }` for the body".to_string()));
                }
                Closer::ReturnValue | Closer::TailExpr => {}
            }
            repair.push(entry);
        }
        if !closers.is_empty() {
            parts.push((
                true,
                format!(
                    "close the remaining open blocks or parentheses with {}",
                    join_closers(&closers)
                ),
            ));
        }
        if tail {
            let (declared, sample) = self.declared_tail_names();
            parts.push((
                false,
                format!(
                    "write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`"
                ),
            ));
        }
        if illegal_main {
            parts.push((
                false,
                format!(
                    "{} and write `fn main() {{ }}`; `main` takes no parameters and declares no return type",
                    self.main_signature_removal()
                ),
            ));
        }
        parts
    }

    /// The declared return type's name and a sample value of that type, for
    /// a completion that has to write a tail value.
    pub(super) fn declared_tail_names(&self) -> (&'static str, &'static str) {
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
        (declared, sample)
    }

    /// Whether a block-level value tail is already the current expression
    /// (an unfinished group inside a tail expression).
    pub(super) fn in_top_level_tail(&self) -> bool {
        self.function_block_depth <= 1 && self.open_closers.contains(&Closer::TailExpr)
    }

    /// The type the innermost enclosing construct requires of the
    /// expression being parsed, from the ordered constraint stack: an inner
    /// operator's operand requirement is nearer than the outer call slot
    /// that contains it.
    pub(super) fn enclosing_requirement(&self) -> Option<HType> {
        if let Some(required) = self
            .enclosing_constraint()
            .and_then(|constraint| constraint.required)
        {
            return Some(required);
        }
        // A block-level tail expression in a value-returning function must
        // produce the declared return type, so an operator or call there is
        // checked against it even though no constraint entry was pushed.
        if self.function_returns_value && !self.function_is_main && self.in_top_level_tail() {
            return self.function_return_type.and_then(|ty| self.hint_type(ty));
        }
        None
    }

    /// The innermost constraint entry with its origin, for a completion that
    /// must name the construct holding the requirement.
    pub(super) fn enclosing_constraint(&self) -> Option<Constraint> {
        self.constraints.last().copied()
    }

    /// The requirement of the operand to the right of `op` given the parsed
    /// left operand: arithmetic and ordering need `Int`, `&&`/`||` need
    /// `Bool`, and `==`/`!=` take the left operand's own type, leaving the
    /// choice open when that type is not known from syntax.
    pub(super) fn binary_rhs_constraint(&self, op: BinOp, lhs: &Expr) -> Option<HType> {
        // The operand rule comes from `HType::binary_operand`; `Eq`/`Ne`
        // report `Unit` there because either value type fits, so those two
        // take the left operand's own syntactic type.
        match HType::binary_operand(op) {
            HType::Unit => match self.static_type(lhs) {
                Some(HType::Int) => Some(HType::Int),
                Some(HType::Bool) => Some(HType::Bool),
                _ => None,
            },
            required => Some(required),
        }
    }

    /// The phrase that replaces the outermost enclosing operator expression
    /// whose result type cannot satisfy the position around it, such as a
    /// comparison in an `Int` call slot (`accept(true == (true`), together
    /// with the number of open `(` that expression contains. `None` when
    /// every operator result fits its outer position.
    pub(super) fn enclosing_result_replacement(&self) -> Option<(String, usize)> {
        for enclosing in &self.enclosing_results {
            let Some(required) = enclosing.outer else {
                continue;
            };
            if enclosing.result == required {
                continue;
            }
            let (name, sample) = match required {
                HType::Int => ("Int", "0"),
                HType::Bool => ("Bool", "true"),
                HType::Unit => continue,
                HType::Record(record) => (record.name, record.sample),
                HType::Variant(variant) => (variant.name, variant.sample),
            };
            let parens = self
                .open_closers
                .iter()
                .skip(enclosing.open_len)
                .filter(|closer| matches!(closer, Closer::Paren | Closer::GroupParen))
                .count();
            return Some((
                format!(
                    "replace the expression with a value of type `{name}` (such as `{sample}`)"
                ),
                parens,
            ));
        }
        None
    }

    /// Whether a completion here replaces the whole enclosing operator
    /// expression with a value of another type: outside a condition, an
    /// enclosing operator's result conflicts with the position around it.
    /// Steps that only repair that expression (an argument replacement, a
    /// call comparison or a call replacement) are moot then.
    pub(super) fn replaces_enclosing_expression(&self) -> bool {
        self.condition_base().is_none() && self.enclosing_result_replacement().is_some()
    }

    /// The type the position around the replaced enclosing operator requires,
    /// when an enclosing operator's result conflicts with it. `None` when
    /// every operator result fits its outer position.
    pub(super) fn enclosing_result_requirement(&self) -> Option<HType> {
        for enclosing in &self.enclosing_results {
            let Some(required) = enclosing.outer else {
                continue;
            };
            if enclosing.result == required {
                continue;
            }
            if matches!(required, HType::Int | HType::Bool) {
                return Some(required);
            }
        }
        None
    }

    /// Help for replacing the enclosing operator expression with a value of
    /// the required type: the replacement removes the open `(` inside that
    /// expression, so they are dropped from the owed closer list and only
    /// the closers around the expression remain. When the expression sits in
    /// a call argument, the enclosing calls' remaining parameters and closers
    /// follow the replacement.
    pub(super) fn eof_replace_expression_help(&self, replacement: &str, parens: usize) -> String {
        let lead = format!("write `)` to close the parenthesised expression and {replacement}");
        if let Some(help) = self.eof_group_replacement_help(&lead) {
            return help;
        }
        self.eof_help_for_accounted(
            &self.open_closers,
            Expected::plain(""),
            &lead,
            &[],
            parens.max(1),
        )
    }

    /// When the expression inside an unfinished group has a type different
    /// from the slot or operand type around the group, the phrase that
    /// replaces it with a value of the required type. `None` when the types
    /// match or the inner type is unknown.
    pub(super) fn group_inner_replacement(&self, inner: &Expr) -> Option<String> {
        let required = self.enclosing_requirement()?;
        let inner_type = self.static_type(inner)?;
        if inner_type == required {
            return None;
        }
        let (name, sample) = match required {
            HType::Int => ("Int", "0"),
            HType::Bool => ("Bool", "true"),
            HType::Unit => return None,
            HType::Record(record) => (record.name, record.sample),
            HType::Variant(variant) => (variant.name, variant.sample),
        };
        Some(format!(
            "replace the value inside the parentheses with an expression of type `{name}` (such as `{sample}`), "
        ))
    }

    /// The index of the `Closer::Block` marker of the condition currently
    /// being parsed, if the parser is inside one.
    pub(super) fn condition_base(&self) -> Option<usize> {
        self.open_closers
            .iter()
            .rposition(|closer| *closer == Closer::Block)
    }

    /// The help for a condition cut off at end of file while a group inside
    /// it is still open: replace the whole condition with a `Bool` comparison
    /// and write the block, counting only the closers outside the condition.
    pub(super) fn eof_condition_in_group_help(&self, block: usize) -> String {
        self.eof_help_for(
            &self.open_closers[..block],
            Expected::plain("`{` to start a block"),
            "replace the condition with a `Bool` comparison such as `0 < 1`",
            &[Closer::Block],
        )
    }

    /// The phrase that closes the parenthesised groups still open at end of
    /// file, counting every open `(` including the one being reported.
    pub(super) fn close_parens_phrase(&self) -> String {
        let parens = self
            .open_closers
            .iter()
            .filter(|closer| matches!(closer, Closer::Paren | Closer::GroupParen))
            .count()
            .max(1);
        if parens <= 1 {
            "write `)` to close the parenthesised expression".to_string()
        } else {
            format!(
                "write `{}` to close the {parens} parenthesised expressions",
                ")".repeat(parens)
            )
        }
    }

    /// The type a syntactic form will have when it checks, read from the
    /// syntax and the pre-scanned declarations without reporting anything.
    pub(super) fn static_type(&self, expr: &Expr) -> Option<HType> {
        match &expr.kind {
            ExprKind::Int(_) => Some(HType::Int),
            ExprKind::Bool(_) => Some(HType::Bool),
            ExprKind::Str(_) => None,
            ExprKind::Var { name, .. } => self.locals.get(name).or_else(|| {
                self.declared
                    .get(name)
                    .and_then(|sig| self.hint_return_type(sig.returns))
            }),
            ExprKind::Call { name, .. } => self
                .declared
                .get(name)
                .and_then(|sig| self.hint_return_type(sig.returns)),
            ExprKind::Print { .. } => Some(HType::Unit),
            ExprKind::Paren(inner) => self.static_type(inner),
            ExprKind::Unary { op, .. } => Some(HType::unary_result(*op)),
            ExprKind::Binary { op, .. } => Some(HType::binary_result(*op)),
            ExprKind::If { .. } | ExprKind::Block(_) => None,
            ExprKind::Construct { .. } | ExprKind::Field { .. } => None,
            ExprKind::Case { .. } | ExprKind::Match { .. } => None,
            ExprKind::Propagate { operand, .. } => match self.static_type(operand) {
                Some(HType::Variant(v)) if v.is_result() => v.case("Ok").and_then(|c| c.payload),
                _ => None,
            },
        }
    }

    /// The phrase that names an illegal `main` signature removal.
    pub(super) fn illegal_main_phrase(&self) -> String {
        format!(
            "{} and write `fn main() {{ }}`",
            self.main_signature_removal()
        )
    }

    /// Help for an unfinished parenthesised expression at end of file when it
    /// is the block's own value.
    ///
    /// An enclosing operator or call slot decides whether the value inside
    /// the parentheses fits before the group closes, so the replacement of
    /// a mismatched literal is named first.
    pub(super) fn eof_grouped_value_help(&self, inner: &Expr) -> String {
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

    pub(super) fn eof_grouped_value_tail(&self, inner: &Expr) -> (String, bool) {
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
    fn eof_grouped_overall_tail(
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
    fn eof_grouped_inner_tail(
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
    pub(super) fn eof_grouped_nested_help(&self, inner: &Expr) -> String {
        let (tail, names_replacement) = self.eof_grouped_nested_tail(inner);
        if names_replacement {
            return tail;
        }
        match self.group_inner_replacement(inner) {
            Some(prefix) => prefixed_sentence(&prefix, &tail),
            None => tail,
        }
    }

    pub(super) fn eof_grouped_nested_tail(&self, inner: &Expr) -> (String, bool) {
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
    pub(super) fn eof_group_end_help(&self, inner: &Expr) -> String {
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
    fn eof_group_end_help_for_position(&self, inner: &Expr) -> String {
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
    fn eof_group_end_in_condition(&self, block: usize, inner: &Expr) -> String {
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
    fn eof_group_end_in_return(&self, return_index: usize, inner: &Expr) -> String {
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
    fn eof_group_end_replacement(&self, inner: &Expr) -> String {
        if let Some((replacement, parens)) = self.enclosing_result_replacement() {
            return self.eof_replace_expression_help(&replacement, parens);
        }
        self.group_replacement_help(inner).unwrap_or_default()
    }

    /// The end-of-file help for a group whose inner literal is replaced:
    /// the replacement prefix moved before the group sentence's first letter,
    /// or `None` when the inner literal fits.
    fn group_replacement_help(&self, inner: &Expr) -> Option<String> {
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

    /// The end-of-file diagnostic for a missing `{` that starts a block: an
    /// illegal `main` signature names the removal, a value-returning
    /// function names the tail value and the closers its nested block still
    /// owes, and any other block only closes the brace it asked for.
    pub(super) fn block_start_eof(&self) -> Diagnostic {
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `{` to start a block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                    self.main_signature_removal()
                ),
            );
        }
        if self.function_returns_value {
            let (declared, sample) = self.declared_tail_names();
            if self.function_block_depth == 0 {
                return Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `{` to start a block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "write `{{ {sample} }}` to start the block and give the function a tail value of type `{declared}`."
                    ),
                );
            }
            // A block nested in a value-returning body (the body of an
            // `if`, `while`, `loop` or `else`) still owes its own
            // `{ }`, every inner block's closer, the function's tail
            // value and the function body's `}`.
            let inner = self.function_block_depth as usize - 1;
            let inner_text = if inner == 0 {
                String::new()
            } else if inner == 1 {
                ", close the inner block with `}`".to_string()
            } else {
                format!(", close {inner} inner blocks with {}", close_braces(inner))
            };
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `{` to start a block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "write `{{ }}` for the block{inner_text}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`."
                ),
            );
        }
        self.unexpected_with(Expected::plain("`{` to start a block"), &[Closer::Brace])
    }

    /// The end-of-file diagnostic for a missing `}` that closes a block: an
    /// illegal `main` signature names the removal, a value-returning body
    /// without a tail value names the tail and the inner closers, and any
    /// other block only closes its innermost brace.
    pub(super) fn block_close_eof(&self) -> Diagnostic {
        if self.function_main_has_parameters || self.function_main_has_return_type {
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `}` to close the block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "{} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type.",
                    self.main_signature_removal()
                ),
            );
        }
        // A value-returning function body with no tail value at
        // all would force E1107 if closed as is: name the tail
        // value and the closer. A nested block also needs its
        // own closer before the function's tail.
        if self.function_returns_value {
            let (declared, sample) = self.declared_tail_names();
            let inner = self.function_block_depth.saturating_sub(1) as usize;
            if inner > 0 {
                return Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `}` to close the block, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    format!(
                        "close the inner block{} with {}, then write a tail value of type `{declared}` (such as `{sample}`) and close the function body with `}}`.",
                        if inner == 1 { "" } else { "s" },
                        close_braces(inner)
                    ),
                );
            }
            return Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `}` to close the block, found end of file",
                "the grammar of Reef does not allow this token here.",
                format!(
                    "write a tail value of type `{declared}` (such as `{sample}`) and close the block with `}}`, or write `return {sample};` and close the block with `}}`."
                ),
            );
        }
        self.unexpected(Expected::naming(
            "`}` to close the block",
            NamedCloser::Brace,
        ))
    }

    /// The end-of-file diagnostic for a `let` cut off right after the
    /// keyword: the missing name, `=`, initializer and `;` are named
    /// together.
    pub(super) fn let_name_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a variable name after `let`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write a variable name, `=`, an initializer and `;` for this `let`",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for a `let` cut off right after `:`: the
    /// missing type, `=`, initializer and `;` are named together.
    pub(super) fn let_type_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a type, `Int` or `Bool`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write a type, `=`, an initializer and `;` for this `let`",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for an M2 `discard` cut off right after the
    /// keyword (RFC 0007 REQ-002): the expression and the statement's `;`
    /// are named together, and the open blocks still close with `}`.
    pub(super) fn discard_expression_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected an expression after `discard`, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write an expression and `;` for the `discard` statement",
                &[],
            ),
        )
    }

    /// The end-of-file diagnostic for a `let` initializer: an annotated
    /// binding whose initializer has another type names the replacement,
    /// and a unit initializer names the statement move. `None` when the
    /// generic `;` completion applies.
    pub(super) fn let_initializer_eof(&self, init: &Expr, ty: Option<Type>) -> Option<Diagnostic> {
        if let Some(annotation) = ty {
            let mismatch = matches!(
                (self.static_type(init), annotation),
                (Some(HType::Int), Type::Bool) | (Some(HType::Bool), Type::Int)
            );
            if mismatch {
                let declared = annotation.name();
                let sample = match annotation {
                    Type::Int => "0",
                    Type::Bool => "false",
                    Type::Record(..) | Type::Option(..) | Type::Result(..) => {
                        self.type_sample(annotation)
                    }
                };
                // The sentence names two edits: the initializer is replaced
                // with the sample value, and the owed `;` and closers follow
                // at the end of the file. The append comes from the same owed
                // closer walk that renders the sentence, so the two actions
                // cannot disagree with it; a completion the shared tail and
                // declaration rules refuse to append (a value-returning body
                // still owes its tail, an illegal `main` fails the
                // declaration checks) records no action, because the
                // replacement alone would leave the program rejected.
                let suffix = format!(
                    "replace the initializer with a value of type `{declared}` (such as `{sample}`) and write `;` after the `let` initializer"
                );
                // The initializer's own `;` has already been popped from
                // the closer stack, so the suffix names it and the append
                // starts with that character; only the enclosing closers
                // below it come from the shared owed-closer walk.
                let (owed, tail) = self.completion_owed(&self.open_closers, None, &[], 0);
                let illegal_main =
                    self.function_main_has_parameters || self.function_main_has_return_type;
                let append = if !tail && !illegal_main && self.program_declares_legal_main() {
                    AppendRepair::closing_text(";", &owed)
                } else {
                    None
                };
                let diagnostic = Diagnostic::new(
                    codes::E0201,
                    self.peek().location,
                    "expected `;` after the `let` initializer, found end of file",
                    "the grammar of Reef does not allow this token here.",
                    self.eof_help(Expected::plain(""), &suffix, &[]),
                );
                return Some(match append {
                    Some(text) => diagnostic
                        .with_repair(RepairAction::Replace {
                            start: init.span.start,
                            end: init.span.end,
                            text: sample.to_string(),
                        })
                        .with_repair(RepairAction::Append { text }),
                    None => diagnostic,
                });
            }
        }
        // A unit initializer (a `print` or a call that returns nothing)
        // cannot initialize a binding: move it to a statement and give
        // the binding a value.
        if matches!(self.static_type(init), Some(HType::Unit)) {
            let (declared, sample) = match ty {
                Some(Type::Int) => ("Int", "0"),
                Some(Type::Bool) => ("Bool", "false"),
                Some(ty @ (Type::Record(..) | Type::Option(..) | Type::Result(..))) => {
                    (ty.name(), self.type_sample(ty))
                }
                None => ("Int", "0"),
            };
            let suffix = match value_kind(init) {
                ExprKind::Print { .. } => format!(
                    "write `;` after the `print` statement, move the `print` before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                ),
                ExprKind::Call { .. } => format!(
                    "write `;` after the call, move the call before the `let`, and initialize the variable with a value of type `{declared}` (such as `{sample}`)"
                ),
                _ => format!(
                    "replace the initializer with a value of type `{declared}` (such as `{sample}`)"
                ),
            };
            return Some(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected `;` after the `let` initializer, found end of file",
                "the grammar of Reef does not allow this token here.",
                self.eof_help(Expected::plain(""), &suffix, &[]),
            ));
        }
        None
    }

    /// The end-of-file diagnostic for a function name cut off right after
    /// `fn`: the sample names a fresh name, the parameter list and body.
    pub(super) fn function_name_eof(&self) -> Diagnostic {
        let sample = self.fresh_function_name();
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a function name, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "write a function name such as `{sample}`, then `() {{ }}` for its parameter list and body at the end of the file."
            ),
        )
    }

    /// The end-of-file diagnostic for a function name whose `(` is missing
    /// at the end of the file. A `main` declaration is the whole program, so
    /// appending the empty parameter list and body is the complete repair the
    /// help names; any other name still needs a `main` function elsewhere.
    /// The append is recorded only when the pre-scan has not already seen a
    /// `main` declaration (a second one would fail E1003) and found no
    /// declaration error, because those fail before any body is checked.
    pub(super) fn function_signature_open_eof(&self, name: &str) -> Diagnostic {
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `(` after the function name, found end of file",
            "the grammar of Reef does not allow this token here.",
            if name == "print" {
                "rename the function away from the reserved builtin `print` and write `() { }` after the new name at the end of the file."
                    .to_string()
            } else {
                format!(
                    "write `() {{ }}` after the function name at the end of the file; `{name}` still needs a parameter list and a body."
                )
            },
        );
        if name == "main" && self.declarations_ok && self.main_declarations == 0 {
            diagnostic.with_repair(RepairAction::Append {
                text: "() { }".to_string(),
            })
        } else {
            diagnostic
        }
    }

    /// The end-of-file diagnostic for a `main` return type cut off right
    /// after `->`.
    pub(super) fn main_return_type_eof(&self, has_parameters: bool) -> Diagnostic {
        let what = if has_parameters {
            "remove the parameter list and the `->` return type"
        } else {
            "remove the `->` return type"
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a type, `Int` or `Bool`, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
            ),
        )
    }

    /// The end-of-file diagnostic for a `main` whose body `{` is missing
    /// after parameters or a return type.
    pub(super) fn main_body_open_eof(
        &self,
        has_parameters: bool,
        has_return_type: bool,
    ) -> Diagnostic {
        let what = if has_parameters && has_return_type {
            "remove the parameter list and the `->` return type"
        } else if has_parameters {
            "remove the parameter list"
        } else {
            "remove the `->` return type"
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `{` to start a block, found end of file",
            "the grammar of Reef does not allow this token here.",
            format!(
                "{what} at the end of the file and write `fn main() {{ }}`; `main` takes no parameters and declares no return type."
            ),
        )
    }

    /// The end-of-file diagnostic for a parameter list cut off right after
    /// its opening `(`: the empty list closes and the body follows. For
    /// `main` the appended `)` and body complete the whole program, so the
    /// diagnostic also records that append action, unless the pre-scan saw a
    /// declaration error or an already-seen `main` (a second one would fail
    /// E1003).
    pub(super) fn empty_parameter_list_eof(&self, function_name: &str) -> Diagnostic {
        let help = if function_name == "main" {
            "write `)` to close the parameter list at the end of the file, then `{}` for the body; `main` takes no parameters."
                .to_string()
        } else if function_name == "print" {
            "rename the function away from the reserved builtin `print`, then write `)` to close the empty parameter list at the end of the file and `{}` for the body."
                .to_string()
        } else {
            "write `)` to close the empty parameter list at the end of the file, then `{}` for the body."
                .to_string()
        };
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        );
        if function_name == "main" && self.declarations_ok && self.main_declarations == 0 {
            diagnostic.with_repair(RepairAction::Append {
                text: ") { }".to_string(),
            })
        } else {
            diagnostic
        }
    }

    /// The end-of-file diagnostic for a missing parameter name in a
    /// non-`main` list that still has room for another parameter.
    pub(super) fn parameter_name_eof(&self, function_name: &str, params: &[Param]) -> Diagnostic {
        let help = if function_name == "print" {
            format!(
                "rename the function away from the reserved builtin `print`, then write a parameter name with a type such as `{}`, `)` and `{{ }}` for the body at the end of the file.",
                self.fresh_parameter_sample(params)
            )
        } else {
            format!(
                "write a parameter name with a type such as `{}`, then `)` and `{{ }}` for the body at the end of the file.",
                self.fresh_parameter_sample(params)
            )
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected a parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        )
    }

    /// The end-of-file diagnostic for a parameter name whose `:` is missing.
    pub(super) fn parameter_colon_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `:` after the parameter name, found end of file",
            "the grammar of Reef does not allow this token here.",
            "write `:` after the parameter name at the end of the file with a type such as `Int`, then `)` to close the parameter list and write `{ }` for the body."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for a non-`main` parameter list that
    /// already reached the limit of REQ-042: adding another parameter would
    /// fail `E0205`, so the help names the removal that leaves a legal
    /// declaration.
    ///
    /// `extra_started` is whether the next parameter has begun (its name or
    /// `: type` is already written); removing only the comma would then leave
    /// that parameter in the list. `given` is how many parameters are already
    /// complete, so an already-oversized list names removing the excess ones.
    pub(super) fn parameter_limit_at_eof(
        &self,
        function_name: &str,
        given: usize,
        extra_started: bool,
        what: &str,
    ) -> Diagnostic {
        let rename = if function_name == "print" {
            "rename the function away from the reserved builtin `print`, and "
        } else {
            ""
        };
        let removal = if given > MAX_FUNCTION_PARAMETERS as usize {
            format!("remove the extra parameters past the limit of {MAX_FUNCTION_PARAMETERS}")
        } else if extra_started {
            format!(
                "remove the `,` and the extra parameter past the limit of {MAX_FUNCTION_PARAMETERS}"
            )
        } else {
            "remove the `,` after the last parameter".to_string()
        };
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found end of file"),
            "the grammar of Reef does not allow this token here.",
            format!(
                "{rename}{removal}, then write `)` to close the parameter list and `{{ }}` for the body at the end of the file; a function declaration may have at most {MAX_FUNCTION_PARAMETERS} parameters."
            ),
        )
    }

    /// The end-of-file diagnostic for an error inside a `main` parameter
    /// list once a parameter has started.
    ///
    /// Completing `fn main(x` into `fn main(x: Int) { }` leaves a program
    /// the checker rejects with `E1006`, so the help names the removal
    /// instead (REQ-072).
    pub(super) fn main_parameter_at_eof(&self, what: &str) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            format!("expected {what}, found {}", describe(&self.peek().kind)),
            "the grammar of Reef does not allow this token here.",
            "remove the parameter list at the end of the file and write `fn main() { }`; `main` takes no parameters."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for a `let` whose name (and optional type)
    /// is followed by end of file before `=`: the initializer and `;` are
    /// still owed, and every open block closer follows them.
    pub(super) fn let_equals_eof(&self) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `=` after the variable name, found end of file",
            "the grammar of Reef does not allow this token here.",
            self.eof_help(
                Expected::plain(""),
                "write `=` and an initializer, then `;` for this `let`",
                &[],
            ),
        )
    }

    /// The non-end-of-file diagnostic for a `let` whose name is followed by
    /// a token other than `=`.
    pub(super) fn let_equals_expected_at(&self, token: &Token) -> Diagnostic {
        Diagnostic::new(
            codes::E0201,
            token.location,
            format!(
                "expected `=` after the variable name, found {}",
                describe(&token.kind)
            ),
            "the grammar of Reef does not allow this token here.",
            "write `=` and an initializer here; a `let` binding must have a value, or remove the declaration."
                .to_string(),
        )
    }

    /// The end-of-file diagnostic for `print` cut off before its `(`.
    pub(super) fn print_keyword_eof(&mut self) -> Diagnostic {
        let (help, repair) = self.eof_print_keyword_help();
        let diagnostic = Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `(` after `print`, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        );
        match repair {
            Some(action) => diagnostic.with_repair(action),
            None => diagnostic,
        }
    }

    /// The end-of-file diagnostic for a parenthesised expression whose `)`
    /// is missing, when the surrounding position names a completion; `None`
    /// when the position has nothing to add and the ordinary request stands.
    pub(super) fn group_close_eof(&self, inner: &Expr) -> Option<Diagnostic> {
        let help = self.eof_group_end_help(inner);
        if help.is_empty() {
            return None;
        }
        Some(Diagnostic::new(
            codes::E0201,
            self.peek().location,
            "expected `)` to close the parenthesised expression, found end of file",
            "the grammar of Reef does not allow this token here.",
            help,
        ))
    }

    /// The end-of-file diagnostic for a call cut off right after its opening
    /// `(`, naming what the callee still needs.
    pub(super) fn empty_argument_list_eof(&self, callee: &str) -> Diagnostic {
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
    pub(super) fn trailing_comma_eof(&self, args_len: usize) -> Diagnostic {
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
    pub(super) fn argument_list_eof(&self, args_len: usize) -> Diagnostic {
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
    pub(super) fn value_tail_eof(&self, expr: &Expr) -> Diagnostic {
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
    pub(super) fn return_type_eof(&self) -> Diagnostic {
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
    pub(super) fn main_signature_removal(&self) -> &'static str {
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
    pub(super) fn return_keyword_eof(&self) -> Diagnostic {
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
    pub(super) fn return_semicolon_eof(&self, value: &Expr) -> Diagnostic {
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
    pub(super) fn after_return_value_eof(&self, value: &Expr) -> String {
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

    /// The closing tokens still owed in a plain list, for a bespoke help.
    pub(super) fn eof_help_closers(&self) -> String {
        let mut closers: Vec<&'static str> = Vec::new();
        for closer in self.open_closers.iter().rev() {
            match closer {
                Closer::Brace => closers.push("`}`"),
                Closer::Paren | Closer::GroupParen => closers.push("`)`"),
                Closer::Semicolon | Closer::Stmt => closers.push("`;`"),
                Closer::Block | Closer::Body | Closer::ReturnValue | Closer::TailExpr => {}
            }
        }
        if closers.is_empty() {
            "the remaining open blocks".to_string()
        } else {
            join_closers(&closers)
        }
    }

    /// At end of file after a condition whose type is `Int`, name the
    /// `Bool` condition and the owed block, with the tail and illegal `main`
    /// completion the shared helper adds.
    pub(super) fn eof_condition_help(&self, cond: &Expr) -> Option<Diagnostic> {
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
    pub(super) fn eof_value_tail_help(&self, expr: &Expr) -> String {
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
    fn m2_value_call_ending_as_statement(&self, inner: &Expr) -> Option<(String, &'static str)> {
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
    fn value_tail_nested_help(&self, inner: &Expr, declared: &str, sample: &str) -> String {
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
    fn value_tail_main_help(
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
    fn value_tail_return_help(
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
    fn value_tail_unit_help(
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
