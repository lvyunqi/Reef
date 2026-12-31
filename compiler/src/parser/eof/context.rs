//! Enclosing expression, condition and result-replacement facts at end of file.
use super::*;

impl Parser<'_> {
    /// The declared return type's name and a sample value of that type, for
    /// a completion that has to write a tail value.
    pub(in crate::parser) fn declared_tail_names(&self) -> (&'static str, &'static str) {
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
    pub(in crate::parser) fn in_top_level_tail(&self) -> bool {
        self.function_block_depth <= 1 && self.open_closers.contains(&Closer::TailExpr)
    }

    /// The type the innermost enclosing construct requires of the
    /// expression being parsed, from the ordered constraint stack: an inner
    /// operator's operand requirement is nearer than the outer call slot
    /// that contains it.
    pub(in crate::parser) fn enclosing_requirement(&self) -> Option<HType> {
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
    pub(in crate::parser) fn enclosing_constraint(&self) -> Option<Constraint> {
        self.constraints.last().copied()
    }

    /// The requirement of the operand to the right of `op` given the parsed
    /// left operand: arithmetic and ordering need `Int`, `&&`/`||` need
    /// `Bool`, and `==`/`!=` take the left operand's own type, leaving the
    /// choice open when that type is not known from syntax.
    pub(in crate::parser) fn binary_rhs_constraint(&self, op: BinOp, lhs: &Expr) -> Option<HType> {
        // The operand rule comes from `HType::binary_operand_rule`;
        // `SameComparable` (`Eq`/`Ne`) takes the left operand's own scalar
        // type when it is known from syntax.
        match HType::binary_operand_rule(op) {
            crate::hir::OperandRule::Exact(required) => Some(required),
            crate::hir::OperandRule::SameComparable => match self.static_type(lhs) {
                Some(t @ (HType::Int | HType::Bool)) => Some(t),
                _ => None,
            },
        }
    }

    /// The phrase that replaces the outermost enclosing operator expression
    /// whose result type cannot satisfy the position around it, such as a
    /// comparison in an `Int` call slot (`accept(true == (true`), together
    /// with the number of open `(` that expression contains. `None` when
    /// every operator result fits its outer position.
    pub(in crate::parser) fn enclosing_result_replacement(&self) -> Option<(String, usize)> {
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
    pub(in crate::parser) fn replaces_enclosing_expression(&self) -> bool {
        self.condition_base().is_none() && self.enclosing_result_replacement().is_some()
    }

    /// The type the position around the replaced enclosing operator requires,
    /// when an enclosing operator's result conflicts with it. `None` when
    /// every operator result fits its outer position.
    pub(in crate::parser) fn enclosing_result_requirement(&self) -> Option<HType> {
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
    pub(in crate::parser) fn eof_replace_expression_help(
        &self,
        replacement: &str,
        parens: usize,
    ) -> String {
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
    pub(in crate::parser) fn group_inner_replacement(&self, inner: &Expr) -> Option<String> {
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
    pub(in crate::parser) fn condition_base(&self) -> Option<usize> {
        self.open_closers
            .iter()
            .rposition(|closer| *closer == Closer::Block)
    }

    /// The phrase that closes the parenthesised groups still open at end of
    /// file, counting every open `(` including the one being reported.
    pub(in crate::parser) fn close_parens_phrase(&self) -> String {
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
}
