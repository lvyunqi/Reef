//! Ordinary-checker bridge for generic template precheck.
//!
//! Template precheck delegates positions and subexpressions that do not
//! reference symbolic `T` locals or call generic templates to a short-lived
//! ordinary `Checker` pre-populated with the visible non-`T` bindings of the
//! enclosing scope (preserving scope boundaries, `mutable` and `parameter`
//! flags). This runs the ordinary `Checker` methods verbatim so context/rmode
//! forwarding, `probe_type` peer types, sibling and position help composition,
//! binding-use help, `BodySummary` and `Result` exit rules stay in one
//! implementation.

use super::*;

#[cfg(test)]
std::thread_local! {
    static PLAIN_BRIDGE_CONSTRUCTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_plain_bridge_constructions() {
    PLAIN_BRIDGE_CONSTRUCTIONS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn plain_bridge_constructions() -> usize {
    PLAIN_BRIDGE_CONSTRUCTIONS.with(|c| c.get())
}

/// One visible local binding supplied to the bridge.
#[derive(Clone, Copy)]
pub(in crate::sema::check) struct BridgeLocal {
    pub(in crate::sema::check) ty: HType,
    pub(in crate::sema::check) mutable: bool,
    pub(in crate::sema::check) parameter: bool,
}

/// Inputs needed to build a `PlainBridge` for one template.
pub(in crate::sema::check) struct BridgeContext<'a> {
    pub(in crate::sema::check) program: &'a ast::Program,
    pub(in crate::sema::check) names: &'a HashMap<String, usize>,
    pub(in crate::sema::check) records: &'a RecordTable,
    pub(in crate::sema::check) function: &'a ast::Function,
    pub(in crate::sema::check) return_type: HType,
    /// Precomputed summary of `function.body` (owned by the template pass).
    pub(in crate::sema::check) body_summary: BodySummary,
}

pub(in crate::sema::check) struct PlainBridge<'a> {
    checker: Checker<'a>,
}

impl<'a> PlainBridge<'a> {
    pub(in crate::sema::check) fn new(
        ctx: BridgeContext<'a>,
        local_scopes: &[HashMap<String, BridgeLocal>],
        loop_depth: usize,
    ) -> Self {
        #[cfg(test)]
        PLAIN_BRIDGE_CONSTRUCTIONS.with(|c| c.set(c.get() + 1));
        let body_cell = std::cell::OnceCell::new();
        let _ = body_cell.set(ctx.body_summary);
        let mut scopes: Vec<HashMap<String, Binding>> = Vec::new();
        let mut next_slot = 0u32;
        for scope in local_scopes {
            let mut map = HashMap::new();
            for (name, local) in scope {
                map.insert(
                    name.clone(),
                    Binding {
                        ty: local.ty,
                        slot: next_slot,
                        id: hir::BindingId(next_slot),
                        mutable: local.mutable,
                        parameter: local.parameter,
                    },
                );
                next_slot += 1;
            }
            scopes.push(map);
        }
        if scopes.is_empty() {
            scopes.push(HashMap::new());
        }
        let checker = Checker {
            program: ctx.program,
            names: ctx.names,
            records: ctx.records,
            function_body: &ctx.function.body,
            function_name: &ctx.function.name,
            scopes,
            next_slot,
            next_binding: next_slot,
            uses: Vec::new(),
            loop_depth: loop_depth as u32,
            return_type: ctx.return_type,
            is_main: false,
            context: Context::Value,
            parenthesised: false,
            body: body_cell,
            edition: Edition::M2,
            result_use: ResultUse::Store,
            result_outer_loc: ctx.function.body.location,
        };
        Self { checker }
    }

    /// Prepares this cached bridge to receive a fresh set of visible scopes
    /// in place: reuses allocated `HashMap` buckets, resets slot counters,
    /// `loop_depth`, `return_type` and recorded uses, and never re-scans the
    /// function body.
    pub(in crate::sema::check) fn begin_scope_sync(
        &mut self,
        scope_count: usize,
        loop_depth: usize,
        return_type: HType,
    ) {
        let count = scope_count.max(1);
        self.checker.scopes.truncate(count);
        while self.checker.scopes.len() < count {
            self.checker.scopes.push(HashMap::new());
        }
        for map in &mut self.checker.scopes {
            map.clear();
        }
        self.checker.next_slot = 0;
        self.checker.next_binding = 0;
        self.checker.loop_depth = loop_depth as u32;
        self.checker.return_type = return_type;
        self.checker.uses.clear();
    }

    /// Inserts one visible binding into scope `scope_idx` during a
    /// `begin_scope_sync` pass, assigning fresh non-colliding slot/binding ids.
    pub(in crate::sema::check) fn push_synced_local(
        &mut self,
        scope_idx: usize,
        name: &str,
        local: BridgeLocal,
    ) {
        let slot = self.checker.next_slot;
        self.checker.next_slot += 1;
        self.checker.next_binding = self.checker.next_slot;
        if let Some(map) = self.checker.scopes.get_mut(scope_idx) {
            map.insert(
                name.to_string(),
                Binding {
                    ty: local.ty,
                    slot,
                    id: hir::BindingId(slot),
                    mutable: local.mutable,
                    parameter: local.parameter,
                },
            );
        }
    }

    pub(in crate::sema::check) fn statement(&mut self, stmt: &ast::Stmt) -> Result<(), Diagnostic> {
        self.checker.statement(stmt).map(|_| ())
    }

    pub(in crate::sema::check) fn infer_with_use(
        &mut self,
        expr: &ast::Expr,
        context: Context,
        rmode: ResultUse,
        outer_loc: Location,
    ) -> Result<HType, Diagnostic> {
        self.checker
            .infer_with_use(expr, context, rmode, outer_loc)
            .map(|e| e.ty)
    }

    pub(in crate::sema::check) fn return_value(
        &mut self,
        expr: &ast::Expr,
    ) -> Result<HType, Diagnostic> {
        self.checker.return_value(expr).map(|e| e.ty)
    }

    pub(in crate::sema::check) fn expected(
        &mut self,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<HType, Diagnostic> {
        self.checker.expected(expr, expected).map(|e| e.ty)
    }

    pub(in crate::sema::check) fn expected_let_init(
        &mut self,
        name: &str,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<HType, Diagnostic> {
        self.checker
            .expected_let_init(name, expr, expected)
            .map(|e| e.ty)
    }

    pub(in crate::sema::check) fn expected_tail(
        &mut self,
        expr: &ast::Expr,
        expected: HType,
    ) -> Result<HType, Diagnostic> {
        self.checker.expected_tail(expr, expected).map(|e| e.ty)
    }

    pub(in crate::sema::check) fn discarded(
        &mut self,
        expr: &ast::Expr,
    ) -> Result<HType, Diagnostic> {
        self.checker.discarded(expr).map(|e| e.ty)
    }

    pub(in crate::sema::check) fn discard_expression(
        &mut self,
        expr: &ast::Expr,
    ) -> Result<HType, Diagnostic> {
        self.checker.discard_expression(expr).map(|e| e.ty)
    }

    pub(in crate::sema::check) fn condition(
        &mut self,
        expr: &ast::Expr,
        keyword: &str,
    ) -> Result<HType, Diagnostic> {
        self.checker.condition(expr, keyword).map(|e| e.ty)
    }
}
