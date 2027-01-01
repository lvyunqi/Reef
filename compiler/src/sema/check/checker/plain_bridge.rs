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

#[cfg(test)]
std::thread_local! {
    static SYNCED_BINDING_INSERTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_synced_binding_insertions() {
    SYNCED_BINDING_INSERTIONS.with(|c| c.set(0));
}

#[cfg(test)]
pub(crate) fn synced_binding_insertions() -> usize {
    SYNCED_BINDING_INSERTIONS.with(|c| c.get())
}

/// One visible local binding supplied to the bridge.
#[derive(Clone, Copy)]
pub(in crate::sema::check) struct BridgeLocal {
    pub(in crate::sema::check) ty: HType,
    pub(in crate::sema::check) placeholder_ty: bool,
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
    /// True when `return_type` is an `HType::Int` placeholder standing in for a
    /// `T`-dependent template return type.
    pub(in crate::sema::check) symbolic_return_type: bool,
    /// Precomputed summary of `function.body` (owned by the template pass).
    pub(in crate::sema::check) body_summary: BodySummary,
}

pub(in crate::sema::check) struct PlainBridge<'a> {
    checker: Checker<'a>,
    synced_ids: Vec<u64>,
    synced_cursors: Vec<usize>,
    slot_cursor: u32,
    free_maps: Vec<HashMap<String, Binding>>,
    function_body_loc: Location,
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
                        placeholder_ty: local.placeholder_ty,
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
            templates: super::super::no_template_symbols(),
            deferred_generics: &[],
            records: ctx.records,
            function_body: &ctx.function.body,
            function_name: &ctx.function.name,
            scopes,
            next_slot,
            next_binding: next_slot,
            uses: Vec::new(),
            loop_depth: loop_depth as u32,
            return_type: ctx.return_type,
            symbolic_return_type: ctx.symbolic_return_type,
            type_param: ctx
                .function
                .type_param
                .as_ref()
                .map(|param| param.name.as_str()),
            is_main: false,
            context: Context::Value,
            parenthesised: false,
            body: body_cell,
            edition: Edition::M2,
            result_use: ResultUse::Store,
            result_outer_loc: ctx.function.body.location,
        };
        let function_body_loc = ctx.function.body.location;
        Self {
            checker,
            synced_ids: Vec::new(),
            synced_cursors: Vec::new(),
            slot_cursor: next_slot,
            free_maps: Vec::new(),
            function_body_loc,
        }
    }

    /// Truncates leftover temporary scopes (e.g. from an earlier bridge call
    /// that returned an error inside a nested block) back down to the
    /// persistent scope prefix, then aligns persistent frames with
    /// `scope_ids` by frame identity. Only frames at positions whose
    /// identity differs from the previous call are cleared and reallocated
    /// (reusing `HashMap` buckets from `free_maps`); unchanged prefix
    /// frames keep their bindings and their log cursors.
    pub(in crate::sema::check) fn begin_scope_sync(
        &mut self,
        scope_ids: &[u64],
        loop_depth: usize,
        return_type: HType,
    ) {
        while self.checker.scopes.len() > self.synced_ids.len() {
            self.recycle_top_scope();
        }
        let target = scope_ids.len().max(1);
        let shared = self.synced_ids.len().min(target);
        let mut keep = 0;
        while keep < shared && self.synced_ids[keep] == scope_ids[keep] {
            keep += 1;
        }
        while self.synced_ids.len() > keep {
            self.synced_ids.pop();
            self.synced_cursors.pop();
        }
        while self.checker.scopes.len() > keep {
            self.recycle_top_scope();
        }
        while self.synced_ids.len() < target {
            let idx = self.synced_ids.len();
            let id = scope_ids.get(idx).copied().unwrap_or(0);
            let mut map = self.free_maps.pop().unwrap_or_default();
            map.clear();
            self.checker.scopes.push(map);
            self.synced_ids.push(id);
            self.synced_cursors.push(0);
        }
        self.checker.next_slot = self.slot_cursor;
        self.checker.next_binding = self.slot_cursor;
        self.checker.loop_depth = loop_depth as u32;
        self.checker.return_type = return_type;
        self.checker.uses.clear();
        self.checker.context = Context::Value;
        self.checker.parenthesised = false;
        self.checker.result_use = ResultUse::Store;
        self.checker.result_outer_loc = self.function_body_loc;
    }

    fn recycle_top_scope(&mut self) {
        if self.checker.scopes.is_empty() {
            return;
        }
        if let Some(mut map) = self.checker.scopes.pop() {
            map.clear();
            self.free_maps.push(map);
        }
    }

    pub(in crate::sema::check) fn synced_cursor(&self, depth: usize) -> usize {
        self.synced_cursors.get(depth).copied().unwrap_or(0)
    }

    pub(in crate::sema::check) fn advance_cursor(&mut self, depth: usize, next: usize) {
        if let Some(c) = self.synced_cursors.get_mut(depth) {
            *c = next;
        }
    }

    /// Inserts one incremental binding into persistent frame `depth`,
    /// assigning a fresh slot/binding id that is never reused for another
    /// binding during the lifetime of this `PlainBridge`.
    pub(in crate::sema::check) fn push_synced_local(
        &mut self,
        depth: usize,
        name: &str,
        local: BridgeLocal,
    ) {
        let slot = self.slot_cursor;
        self.slot_cursor += 1;
        self.checker.next_slot = self.slot_cursor;
        self.checker.next_binding = self.slot_cursor;
        #[cfg(test)]
        SYNCED_BINDING_INSERTIONS.with(|c| c.set(c.get() + 1));
        if let Some(map) = self.checker.scopes.get_mut(depth) {
            map.insert(
                name.to_string(),
                Binding {
                    ty: local.ty,
                    slot,
                    id: hir::BindingId(slot),
                    mutable: local.mutable,
                    parameter: local.parameter,
                    placeholder_ty: local.placeholder_ty,
                },
            );
        }
    }

    /// Runs `Checker::statement` inside a dedicated temporary innermost
    /// scope so declarations made by `statement()` never write into synced
    /// persistent frames (and `if`/`while`/`block` inner scopes pop
    /// normally above it). For a `let` statement returns the ordinary
    /// checker's inferred `HType` for the new binding.
    /// Exposes the ordinary checker's collision-free local suggestion name
    /// for an immutable parameter assignment delegated to precheck (because
    /// its right-hand side mentions `T`) so `E1106` help matches verbatim.
    pub(in crate::sema::check) fn fresh_local_name(&self, name: &str) -> String {
        self.checker.fresh_local_name(name)
    }

    /// Read-only `Checker::probe_type` in the given context, never reading a
    /// `placeholder_ty` binding as a real layout (`probe_type` uses
    /// `known_type()`, which is `None` for placeholders). Used by template
    /// binary precheck to compute peer operand types identically to
    /// `Checker::check_binary`.
    pub(in crate::sema::check) fn probe_type_in(
        &mut self,
        expr: &ast::Expr,
        context: Context,
    ) -> Option<HType> {
        let saved = self.checker.context;
        self.checker.context = context;
        let out = self.checker.probe_type(expr);
        self.checker.context = saved;
        out
    }

    pub(in crate::sema::check) fn statement(
        &mut self,
        stmt: &ast::Stmt,
    ) -> Result<Option<HType>, Diagnostic> {
        self.checker.next_slot = self.slot_cursor;
        self.checker.next_binding = self.slot_cursor;
        let map = self.free_maps.pop().unwrap_or_default();
        self.checker.scopes.push(map);
        let result = self.checker.statement(stmt);
        let inferred = match (&result, stmt) {
            (Ok(_), ast::Stmt::Let { name, .. }) => self
                .checker
                .scopes
                .last()
                .and_then(|m| m.get(name))
                .map(|b| b.ty),
            _ => None,
        };
        self.recycle_top_scope();
        self.checker.next_slot = self.slot_cursor;
        self.checker.next_binding = self.slot_cursor;
        result.map(|_| inferred)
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
