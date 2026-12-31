//! Top-level declaration pre-scan for parser completion context.
//!
//! Reads `fn`, `record` and `variant` signatures before any body is
//! parsed so completions know declared arities, field types and cases
//! even when a later declaration is malformed.

use super::*;

/// One pre-scanned top-level declaration: its name, signature, whether its
/// parameter list repeats a parameter name, and the token index after its
/// body.
struct ScannedSignature {
    name: String,
    sig: FunctionSig,
    duplicate_param: bool,
    next: usize,
}

/// Reads the top-level `fn` declarations of `tokens` into their signatures.
///
/// Only the shape the grammar accepts at top level is read: `fn NAME (
/// [param {, param}] ) [-> type] block`. A declaration that does not fit is
/// skipped rather than trusted, so a malformed prefix can never supply a
/// wrong arity to a completion.
pub(in crate::parser) fn scan_function_signatures(
    tokens: &[Token],
    edition: Edition,
) -> ProgramScan {
    let mut declared = std::collections::HashMap::new();
    let mut records = std::collections::HashMap::new();
    let mut variants = std::collections::HashMap::new();
    let mut main_declarations = 0usize;
    let mut declarations_ok = true;
    let mut i = 0usize;
    while i < tokens.len() {
        if edition == Edition::M2
            && matches!(&tokens[i].kind, TokenKind::Ident(name) if name == "record")
            && let Some((name, sig, next)) = scan_record(tokens, i)
        {
            records.entry(name).or_insert(sig);
            i = next;
            continue;
        }
        if edition == Edition::M2
            && matches!(&tokens[i].kind, TokenKind::Ident(name) if name == "variant")
        {
            if let Some((name, sig, next)) = scan_variant(tokens, i) {
                variants.entry(name).or_insert(sig);
                i = next;
                continue;
            }
            // Malformed variant declaration: skip past its `{` body when
            // present so identifiers inside it are never read as `fn`.
            let open = (i + 2..tokens.len().min(i + 8))
                .find(|&index| tokens[index].kind == TokenKind::LBrace);
            i = match open {
                Some(open_index) => skip_block_body(tokens, open_index),
                None => i + 1,
            };
            continue;
        }
        if tokens[i].kind != TokenKind::Fn {
            i += 1;
            continue;
        }
        if let Some(scanned) = scan_signature(tokens, i, edition) {
            if scanned.name == "main" {
                main_declarations += 1;
            }
            if scanned.name == "print"
                || declared.contains_key(&scanned.name)
                || scanned.sig.params.len() > MAX_FUNCTION_PARAMETERS as usize
                || scanned.duplicate_param
            {
                declarations_ok = false;
            }
            declared.insert(scanned.name, scanned.sig);
            // Skip the body so a `fn` inside it is never read as top level.
            i = scanned.next;
            continue;
        }
        i += 1;
    }
    ProgramScan {
        declared,
        records,
        variants,
        main_declarations,
        declarations_ok,
    }
}

/// Reads one top-level `variant Name { Case[(type)], ... }` shape starting
/// at the `variant` identifier at `start`, returning its name, cases and
/// the index just past its closing `}`. Returns `None` when the shape is
/// malformed so the main parser reports the syntax error.
fn scan_variant(tokens: &[Token], start: usize) -> Option<(String, VariantSig, usize)> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) && name != "Option" => {
            name.clone()
        }
        _ => return None,
    };
    if tokens.get(start + 2).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let mut j = start + 3;
    let mut cases = Vec::new();
    loop {
        let case_name = match &tokens.get(j).map(|token| &token.kind) {
            Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) => name.clone(),
            _ => return None,
        };
        j += 1;
        let payload = if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::LParen) {
            j += 1;
            let token = tokens.get(j)?;
            let ty = match &token.kind {
                TokenKind::IntType => Type::Int,
                TokenKind::BoolType => Type::Bool,
                TokenKind::Ident(ty_name)
                    if !is_m2_reserved_name(ty_name) && ty_name != "Option" =>
                {
                    Type::Record(intern::intern(ty_name), token.location)
                }
                _ => return None,
            };
            j += 1;
            if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RParen) {
                return None;
            }
            j += 1;
            Some(ty)
        } else {
            None
        };
        cases.push((case_name, payload));
        match tokens.get(j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                j += 1;
                if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::RBrace) {
                    break;
                }
            }
            Some(TokenKind::RBrace) => break,
            _ => return None,
        }
    }
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RBrace) {
        return None;
    }
    Some((name, VariantSig { cases }, j + 1))
}

/// Reads one top-level record declaration starting at the `record`
/// identifier at `start`: returns its name, fields and the token index after
/// its closing `}` when the whole shape matches the grammar.
fn scan_record(tokens: &[Token], start: usize) -> Option<(String, RecordSig, usize)> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) if !is_m2_reserved_name(name) && name != "Option" => {
            name.clone()
        }
        _ => return None,
    };
    if tokens.get(start + 2).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let mut j = start + 3;
    let mut fields = Vec::new();
    loop {
        let field = match &tokens.get(j).map(|token| &token.kind) {
            Some(TokenKind::Ident(name)) if name != "record" && name != "discard" => name.clone(),
            _ => return None,
        };
        if tokens.get(j + 1).map(|t| &t.kind) != Some(&TokenKind::Colon) {
            return None;
        }
        let type_token = tokens.get(j + 2)?;
        let ty = match &type_token.kind {
            TokenKind::IntType => Type::Int,
            TokenKind::BoolType => Type::Bool,
            TokenKind::Ident(name) if name != "record" && name != "discard" => {
                Type::Record(intern::intern(name), type_token.location)
            }
            _ => return None,
        };
        fields.push((field, ty));
        j += 3;
        match tokens.get(j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                j += 1;
                if tokens.get(j).map(|t| &t.kind) == Some(&TokenKind::RBrace) {
                    break;
                }
            }
            Some(TokenKind::RBrace) => break,
            _ => return None,
        }
    }
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::RBrace) {
        return None;
    }
    Some((name, RecordSig { fields }, j + 1))
}

/// Reads one `fn` declaration starting at the `fn` token at `start`:
/// returns its name, signature, repeated-parameter flag and the token index
/// after its body when the whole shape matches the grammar.
fn scan_signature(tokens: &[Token], start: usize, edition: Edition) -> Option<ScannedSignature> {
    let name = match &tokens.get(start + 1).map(|token| &token.kind) {
        Some(TokenKind::Ident(name)) => Some(name.clone()),
        Some(TokenKind::Print) => Some("print".to_string()),
        _ => None,
    }?;
    let mut j = start + 2;
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::LParen) {
        return None;
    }
    j += 1;
    let (params, duplicate_param) = scan_parameters(tokens, &mut j, edition)?;
    let returns = scan_return_type(tokens, &mut j, edition)?;
    if tokens.get(j).map(|t| &t.kind) != Some(&TokenKind::LBrace) {
        return None;
    }
    let next = skip_block_body(tokens, j);
    Some(ScannedSignature {
        name,
        sig: FunctionSig { params, returns },
        duplicate_param,
        next,
    })
}

/// Reads the parameter list after its opening `(` into the parameter types,
/// leaving `j` after the closing `)`; `None` when a parameter does not fit.
/// The flag reports whether two parameters share a name (E1004).
fn scan_parameters(tokens: &[Token], j: &mut usize, edition: Edition) -> Option<(Vec<Type>, bool)> {
    let mut params = Vec::new();
    let mut duplicate_param = false;
    if tokens.get(*j).map(|t| &t.kind) == Some(&TokenKind::RParen) {
        *j += 1;
        return Some((params, duplicate_param));
    }
    let mut seen = std::collections::HashSet::new();
    loop {
        let name = match tokens.get(*j).map(|t| &t.kind) {
            Some(TokenKind::Ident(name))
                if tokens.get(*j + 1).map(|t| &t.kind) == Some(&TokenKind::Colon) =>
            {
                name.as_str()
            }
            _ => return None,
        };
        if !seen.insert(name.to_string()) {
            duplicate_param = true;
        }
        let (ty, next) = scan_written_type(tokens, *j + 2, edition)?;
        params.push(ty);
        *j = next;
        match tokens.get(*j).map(|t| &t.kind) {
            Some(TokenKind::Comma) => {
                *j += 1;
                // The M2 edition accepts one trailing comma before `)`.
                if edition == Edition::M2
                    && tokens.get(*j).map(|t| &t.kind) == Some(&TokenKind::RParen)
                {
                    *j += 1;
                    break;
                }
            }
            Some(TokenKind::RParen) => {
                *j += 1;
                break;
            }
            _ => return None,
        }
    }
    Some((params, duplicate_param))
}

/// Reads an optional `-> type` return type, leaving `j` after it. The outer
/// `Option` is `None` when an arrow is not followed by a type name (the
/// declaration is not trusted), `Some(None)` when no arrow follows and
/// `Some(Some(ty))` when one does.
fn scan_return_type(tokens: &[Token], j: &mut usize, edition: Edition) -> Option<Option<Type>> {
    if tokens.get(*j).map(|t| &t.kind) != Some(&TokenKind::Arrow) {
        return Some(None);
    }
    let (returns, next) = scan_written_type(tokens, *j + 1, edition)?;
    *j = next;
    Some(Some(returns))
}

/// Reads one written type (`Int`, `Bool`, a declared name, or `Option<...>`)
/// at token index i, returning the type and next index.
fn scan_written_type(tokens: &[Token], i: usize, edition: Edition) -> Option<(Type, usize)> {
    let token = tokens.get(i)?;
    match &token.kind {
        TokenKind::IntType => Some((Type::Int, i + 1)),
        TokenKind::BoolType => Some((Type::Bool, i + 1)),
        TokenKind::Ident(name) if edition == Edition::M2 && !is_m2_reserved_name(name) => {
            if name == "Option" && tokens.get(i + 1).map(|t| &t.kind) == Some(&TokenKind::Lt) {
                let (inner, after_inner) = scan_written_type(tokens, i + 2, edition)?;
                if tokens.get(after_inner).map(|t| &t.kind) != Some(&TokenKind::Gt) {
                    return None;
                }
                let leaked: &'static Type = intern::intern_ast_type(inner);
                Some((Type::Option(leaked, token.location), after_inner + 1))
            } else if name == "Result" && tokens.get(i + 1).map(|t| &t.kind) == Some(&TokenKind::Lt)
            {
                let (ok_ty, after_ok) = scan_written_type(tokens, i + 2, edition)?;
                if tokens.get(after_ok).map(|t| &t.kind) != Some(&TokenKind::Comma) {
                    return None;
                }
                let (err_ty, after_err) = scan_written_type(tokens, after_ok + 1, edition)?;
                if tokens.get(after_err).map(|t| &t.kind) != Some(&TokenKind::Gt) {
                    return None;
                }
                let ok_static = intern::intern_ast_type(ok_ty);
                let err_static = intern::intern_ast_type(err_ty);
                Some((
                    Type::Result(ok_static, err_static, token.location),
                    after_err + 1,
                ))
            } else {
                Some((Type::Record(intern::intern(name), token.location), i + 1))
            }
        }
        _ => None,
    }
}

/// Skips a function body starting at its opening `{` at `open`, returning
/// the index after the matching `}` (or at the end-of-file token).
fn skip_block_body(tokens: &[Token], open: usize) -> usize {
    let mut j = open;
    let mut depth = 0usize;
    while j < tokens.len() {
        match tokens[j].kind {
            TokenKind::LBrace => depth += 1,
            TokenKind::RBrace => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    j += 1;
                    break;
                }
            }
            TokenKind::Eof => break,
            _ => {}
        }
        j += 1;
    }
    j
}
