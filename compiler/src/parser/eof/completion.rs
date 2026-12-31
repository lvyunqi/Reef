//! End-of-file completion sentences and owed-closer walks for `parser/eof`.
use super::*;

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
    pub(in crate::parser) fn eof_help(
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
    pub(in crate::parser) fn eof_help_with_repair(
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
    pub(in crate::parser) fn eof_help_for(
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
    pub(in crate::parser) fn eof_help_for_accounted(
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
    pub(in crate::parser) fn eof_help_for_accounted_repair(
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
    pub(super) fn eof_completion(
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
            && named_is_innermost
            && !self.unsafe_semicolon_after_value_block(open);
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

    /// Under M2 a block-like `if`, `match` or `{ ... }` takes no trailing
    /// semicolon (RFC 0007 REQ-001). When a statement's `;` is still open
    /// below an open `{` block inside the expression (for example
    /// `let x = if true {`), appending `};` closes the block into a value
    /// position that requires an `else` and also appends an illegal `;`
    /// after the block expression. Such completions stay prose-only.
    pub(super) fn unsafe_semicolon_after_value_block(&self, open: &[Closer]) -> bool {
        if self.edition != Edition::M2 {
            return false;
        }
        let Some(last_brace) = open.iter().rposition(|c| *c == Closer::Brace) else {
            return false;
        };
        // A `;` owed below the innermost open `{` belongs to an outer
        // `let`/assignment whose initializer is the block-like expression.
        open[..last_brace]
            .iter()
            .any(|c| matches!(c, Closer::Semicolon | Closer::Stmt))
    }

    /// The closers still owed after the named closer and the accounted
    /// parentheses are removed, and whether the last owed brace was replaced
    /// by a tail value clause.
    pub(super) fn completion_owed(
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
    pub(super) fn eof_closing_parts(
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

    /// Expects the `;` terminating a `let` or assignment statement after its
    /// value expression `value` has parsed. Offers the mechanical `;` append
    /// only when `value` is already a self-contained value at EOF; a bare type
    /// name (`Point`), a string literal, or an `if` missing `else` needs a
    /// value edit that an append cannot express (REQ-902).
    pub(in crate::parser) fn expect_statement_semicolon(
        &mut self,
        value: &Expr,
        what: Expected,
    ) -> Result<Location, Diagnostic> {
        if self.peek().kind == TokenKind::Eof
            && self.edition == Edition::M2
            && !self.statement_value_complete_at_eof(value)
        {
            return Err(Diagnostic::new(
                codes::E0201,
                self.peek().location,
                "expected a value before `;` at the end of file",
                "the preceding expression does not produce a value that this statement can store or return.",
                "give the statement a complete value expression (for example a constructor with its arguments or a complete `if` with `else`), then write `;` and close the block with `}`.".to_string(),
            ));
        }
        self.expect(&TokenKind::Semicolon, what)
    }

    pub(super) fn statement_value_complete_at_eof(&self, expr: &Expr) -> bool {
        if missing_else_in_value_if(expr) {
            return false;
        }
        let mut inner = expr;
        while let ExprKind::Paren(next) = &inner.kind {
            inner = next;
        }
        match &inner.kind {
            ExprKind::Int(_) | ExprKind::Bool(_) => true,
            ExprKind::Var { name, .. } => self.locals.get(name).is_some(),
            ExprKind::Construct { .. } | ExprKind::Field { .. } => true,
            ExprKind::If { else_block, .. } => else_block.is_some(),
            ExprKind::Unary { .. } | ExprKind::Binary { .. } | ExprKind::Call { .. } => match self
                .static_type(inner)
            {
                Some(ht) => ht != HType::Unit && !matches!(ht, HType::Variant(v) if v.is_result()),
                None => false,
            },
            ExprKind::Str(_)
            | ExprKind::Print { .. }
            | ExprKind::Case { .. }
            | ExprKind::Match { .. }
            | ExprKind::Block(_)
            | ExprKind::Propagate { .. }
            | ExprKind::Paren(_) => false,
        }
    }

    /// The closing tokens still owed in a plain list, for a bespoke help.
    pub(in crate::parser) fn eof_help_closers(&self) -> String {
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

    /// The type a syntactic form will have when it checks, read from the
    /// syntax and the pre-scanned declarations without reporting anything.
    pub(in crate::parser) fn static_type(&self, expr: &Expr) -> Option<HType> {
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
    pub(in crate::parser) fn illegal_main_phrase(&self) -> String {
        format!(
            "{} and write `fn main() {{ }}`",
            self.main_signature_removal()
        )
    }
}
