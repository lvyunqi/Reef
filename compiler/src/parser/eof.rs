//! End-of-file completion help for the parser.
//!
//! These methods read the parser's still-open closers, constraint stack,
//! enclosing operators and call frames to name a completion that leaves a
//! legal program. They live in a child module so `mod.rs` stays focused on
//! parsing.

use super::*;

#[path = "eof/completion.rs"]
mod completion;
#[path = "eof/context.rs"]
mod context;
#[path = "eof/group.rs"]
mod group;
#[path = "eof/stmts.rs"]
mod stmts;
#[path = "eof/value_tail.rs"]
mod value_tail;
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
