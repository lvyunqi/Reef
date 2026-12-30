//! Resource analysis: places, loans, control-flow edges and cleanup
//! verification for M2 (`docs/design/m2/ownership.md`, step 07 of
//! `docs/development/m2-delivery.md`).
//!
//! This step is internal to the compiler. It introduces the place/loan
//! model, explicit resource control-flow graphs, forward fixed-point
//! move/loan analysis, per-scope cleanup plans and an independent verifier
//! before exposing heap-owning source types. A test-only owner interpreter
//! with unique allocation ids and observable release traces exercises
//! release ordering, live flags and cleanup on every exit path.

mod analyze;
mod graph;
mod model;
mod runtime;
mod verify;

use crate::hir;
use graph::GraphBuilder;

/// Runs resource lowering, fixed-point analysis and independent cleanup
/// verification over every function of a checked program.
///
/// Current M2 types (`Int`, `Bool`, scalar records and variants) are all
/// `Copy`, so no owner obligations arise yet; running the pipeline here
/// keeps the graph builder and verifier wired to real typed bodies and
/// verifies layout consistency ahead of heap value introduction.
pub(crate) fn verify_hir_program(program: &hir::Program) -> Result<(), String> {
    for function in &program.functions {
        let graph = GraphBuilder::from_hir(function);
        let facts = analyze::analyze_graph(&graph)
            .map_err(|error| format!("function `{}` resource error: {error:?}", function.name))?;
        verify::verify_resource_plan(&graph, &facts).map_err(|error| {
            format!(
                "function `{}` cleanup verification failed: {error:?}",
                function.name
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
