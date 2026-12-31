//! Pure type-parameter substitution and layout conversion helpers for
//! generic monomorphization (split from `generic.rs`, no behaviour change).

use crate::ast::{self, Expr, ExprKind, Stmt, Type};
use crate::diag::Location;
use crate::hir::HType;
use crate::intern;

pub(super) fn type_mentions_param(ty: Type, param: &str) -> bool {
    if param.is_empty() {
        return false;
    }
    match ty {
        Type::Record(name, _) => name == param,
        Type::Option(inner, _) => type_mentions_param(*inner, param),
        Type::Result(ok, err, _) => {
            type_mentions_param(*ok, param) || type_mentions_param(*err, param)
        }
        Type::Int | Type::Bool => false,
    }
}

pub(super) fn subst_type(ty: Type, param: &str, replacement: Type) -> Type {
    match ty {
        Type::Record(name, _) if name == param => replacement,
        Type::Option(inner, loc) => {
            let inner = subst_type(*inner, param, replacement);
            Type::Option(intern::intern_ast_type(inner), loc)
        }
        Type::Result(ok, err, loc) => {
            let ok = subst_type(*ok, param, replacement);
            let err = subst_type(*err, param, replacement);
            Type::Result(
                intern::intern_ast_type(ok),
                intern::intern_ast_type(err),
                loc,
            )
        }
        other => other,
    }
}

pub(super) fn subst_let_types_in_expr(expr: &mut Expr, param: &str, replacement: Type) {
    match &mut expr.kind {
        ExprKind::Paren(inner)
        | ExprKind::Unary { operand: inner, .. }
        | ExprKind::Propagate { operand: inner, .. } => {
            subst_let_types_in_expr(inner, param, replacement);
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            subst_let_types_in_expr(lhs, param, replacement);
            subst_let_types_in_expr(rhs, param, replacement);
        }
        ExprKind::Print { args, .. } | ExprKind::Call { args, .. } => {
            for a in args {
                subst_let_types_in_expr(a, param, replacement);
            }
        }
        ExprKind::Construct { fields, .. } => {
            for f in fields {
                subst_let_types_in_expr(&mut f.value, param, replacement);
            }
        }
        ExprKind::Case { value, .. } => {
            if let Some(v) = value {
                subst_let_types_in_expr(v, param, replacement);
            }
        }
        ExprKind::Field { base, .. } => subst_let_types_in_expr(base, param, replacement),
        ExprKind::If {
            branches,
            else_block,
        } => {
            for (cond, b) in branches {
                subst_let_types_in_expr(cond, param, replacement);
                subst_let_types_in_block(b, param, replacement);
            }
            if let Some(b) = else_block {
                subst_let_types_in_block(b, param, replacement);
            }
        }
        ExprKind::Block(b) => subst_let_types_in_block(b, param, replacement),
        ExprKind::Match {
            scrutinee, arms, ..
        } => {
            subst_let_types_in_expr(scrutinee, param, replacement);
            for arm in arms {
                subst_let_types_in_block(&mut arm.body, param, replacement);
            }
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Var { .. } => {}
    }
}

pub(super) fn subst_let_types_in_block(block: &mut ast::Block, param: &str, replacement: Type) {
    for stmt in &mut block.statements {
        match stmt {
            Stmt::Let { ty, init, .. } => {
                if let Some(want) = ty {
                    *want = subst_type(*want, param, replacement);
                }
                subst_let_types_in_expr(init, param, replacement);
            }
            Stmt::Assign { value, .. }
            | Stmt::Discard { expr: value, .. }
            | Stmt::Expr { expr: value } => subst_let_types_in_expr(value, param, replacement),
            Stmt::If {
                branches,
                else_block,
            } => {
                for (cond, b) in branches {
                    subst_let_types_in_expr(cond, param, replacement);
                    subst_let_types_in_block(b, param, replacement);
                }
                if let Some(b) = else_block {
                    subst_let_types_in_block(b, param, replacement);
                }
            }
            Stmt::While { cond, body } => {
                subst_let_types_in_expr(cond, param, replacement);
                subst_let_types_in_block(body, param, replacement);
            }
            Stmt::Loop { body } | Stmt::Block(body) => {
                subst_let_types_in_block(body, param, replacement);
            }
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    subst_let_types_in_expr(v, param, replacement);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        subst_let_types_in_expr(tail, param, replacement);
    }
}

pub(super) fn htype_to_type(ht: HType, loc: Location) -> Type {
    match ht {
        HType::Int => Type::Int,
        HType::Bool => Type::Bool,
        HType::Unit => Type::Int,
        HType::Record(r) => Type::Record(r.name, loc),
        HType::Variant(v) => {
            if v.builtin && v.builtin_name == Some("Option") {
                let inner = v
                    .case("Some")
                    .and_then(|c| c.payload)
                    .map(|t| htype_to_type(t, loc))
                    .unwrap_or(Type::Int);
                Type::Option(intern::intern_ast_type(inner), loc)
            } else {
                Type::Record(v.name, loc)
            }
        }
    }
}

/// Converts a concrete non-unit value `HType` to an AST `Type` for value-type
/// reasoning. `HType::Unit`, `Result` and other non-value positions return
/// `None` rather than substituting `Int`.
pub(super) fn value_htype_to_ast(ht: HType, loc: Location) -> Option<Type> {
    if ht == HType::Unit || matches!(ht, HType::Variant(v) if v.is_result()) {
        return None;
    }
    match ht {
        HType::Int => Some(Type::Int),
        HType::Bool => Some(Type::Bool),
        HType::Record(r) => Some(Type::Record(r.name, loc)),
        HType::Variant(v) if v.builtin && v.builtin_name == Some("Option") => {
            let inner = v.case("Some").and_then(|c| c.payload)?;
            let inner_ty = value_htype_to_ast(inner, loc)?;
            Some(Type::Option(intern::intern_ast_type(inner_ty), loc))
        }
        HType::Variant(v) => Some(Type::Record(v.name, loc)),
        _ => None,
    }
}
