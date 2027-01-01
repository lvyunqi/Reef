//! Shared native build-and-run helpers for `generic_aot` differential tests.
//!
//! Centralizes the Linux x86-64 platform gate, 5s-timeout native execution and
//! generic-vs-manual stdout/stderr/exit parity assertion shared by every
//! semantic submodule.

#![allow(dead_code)]

use std::fs;
use std::time::Duration;

use super::super::support::{Run, TempDir, reef, run_program_with_timeout};

pub(super) fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

macro_rules! require_linux {
    () => {
        if !super::harness::supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

pub(crate) use require_linux;

pub(super) fn build_and_run(tag: &str, source: &str) -> Run {
    let dir = TempDir::new(tag);
    let file_name = format!("{tag}.rf");
    let input = dir.join(&file_name);
    fs::write(&input, source).expect("write source");
    let built = reef(
        &dir,
        &[
            "build",
            input.to_str().expect("utf8 path"),
            "--edition=m2",
            "-o",
            tag,
        ],
    );
    assert_eq!(built.status, 0, "{tag} build failed:\n{}", built.err());
    run_program_with_timeout(&dir.join(tag), Duration::from_secs(5))
        .unwrap_or_else(|| panic!("{tag} did not terminate within 5s"))
}

pub(super) fn assert_generic_matches_manual(
    tag: &str,
    generic: &str,
    manual: &str,
    expected: &str,
) {
    let g = build_and_run(&format!("{tag}_g"), generic);
    let m = build_and_run(&format!("{tag}_m"), manual);
    assert_eq!(g.status, 0, "{tag} generic exited nonzero: {}", g.err());
    assert_eq!(m.status, 0, "{tag} manual exited nonzero: {}", m.err());
    assert_eq!(
        (g.status, g.out(), g.err()),
        (m.status, m.out(), m.err()),
        "{tag}: generic and handwritten specializations diverged"
    );
    assert_eq!(g.out(), expected, "{tag}: unexpected stdout");
    assert_eq!(g.err(), "", "{tag}: unexpected stderr");
}
