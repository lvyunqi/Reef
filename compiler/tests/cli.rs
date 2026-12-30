//! Command line interface tests for the `reef` driver.
//!
//! These tests cover the command line contract of [cli.md](../../docs/spec/cli.md):
//! help and version output, output path handling, exit statuses, usage and
//! driver errors, and the artifacts a build leaves behind. Tests that need a
//! successful build return early on hosts without the Linux x86-64 backend,
//! exactly like the end-to-end suite.

mod support;

use std::fs;
use std::path::Path;
use std::process::Command;

use support::*;

/// The top-level usage summary printed by `reef --help` and by top-level
/// usage errors.
const TOP_USAGE: &str = "usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]\n       reef --version\n       reef --help";

/// The usage summary printed by `reef build --help` and by build usage
/// errors.
const BUILD_USAGE: &str =
    "usage: reef build <file.rf> [-o <output>] [--error-format=text|json] [--edition=m1|m2]";

/// Returns whether the backend and linker are available on this host.
fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// Returns from the calling test when the host has no supported backend.
macro_rules! require_linux {
    () => {
        if !supported() {
            eprintln!("skipping: the backend targets Linux x86-64 only");
            return;
        }
    };
}

/// The sorted entry names of an arbitrary directory.
fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .expect("read directory")
        .map(|entry| {
            entry
                .expect("read directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// Writes an executable shell stand-in atomically: write a temp file, set its
/// mode, then rename it over `path`. Replacing the inode instead of writing it
/// in place means a reader of `path` never sees a partially written script; a
/// concurrent test thread's fork can still inherit the temp file's writable
/// descriptor until it execs or exits, so this helper does not by itself rule
/// out an ETXTBSY (os error 26) launch of the stand-in.
#[cfg(unix)]
fn write_executable_script(path: &std::path::Path, script: impl AsRef<str>) {
    use std::os::unix::fs::PermissionsExt;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, script.as_ref()).expect("write cc stand-in");
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)).expect("make cc executable");
    fs::rename(&tmp, path).expect("install cc stand-in");
}

/// Runs `reef` in `dir` with `args` and extra environment variables.
fn reef_env(dir: &TempDir, args: &[&str], envs: &[(&str, &str)]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_reef"));
    command.current_dir(dir.path()).args(args);
    for (key, value) in envs {
        command.env(key, value);
    }
    let output = command
        .output()
        .unwrap_or_else(|error| panic!("run reef {args:?}: {error}"));
    Run {
        stdout: output.stdout,
        stderr: output.stderr,
        status: output.status.code().unwrap_or(-1),
    }
}

/// Asserts that `run` is exactly the usage error `message` followed by
/// `usage`.
fn assert_usage_error(dir: &TempDir, args: &[&str], message: &str, usage: &str) {
    let run = reef(dir, args);
    assert_eq!(
        run.status,
        2,
        "reef {args:?} did not exit with status 2:\n{}",
        run.err()
    );
    assert_eq!(run.out(), "", "reef {args:?} wrote to standard output");
    assert_eq!(
        run.err(),
        format!("error: {message}\n{usage}\n"),
        "stderr for reef {args:?}"
    );
}

/// Asserts that `run` is a failed build reported as a single driver-error
/// line mentioning `fragment`.
fn assert_driver_error(run: &Run, fragment: &str) {
    assert_eq!(run.status, 1, "expected a failed build:\n{}", run.err());
    assert_eq!(run.out(), "", "a driver error wrote to standard output");
    let stderr = run.err();
    assert!(
        stderr.starts_with("error: "),
        "a driver error starts with `error: `: {stderr:?}"
    );
    assert!(
        stderr.contains(fragment),
        "a driver error should mention {fragment:?}: {stderr:?}"
    );
    assert!(
        stderr.ends_with('\n'),
        "driver error has no final line feed"
    );
    assert_eq!(
        stderr.matches('\n').count(),
        1,
        "a driver error must be one line: {stderr:?}"
    );
    assert!(
        !stderr.contains("error["),
        "a source diagnostic leaked into a driver error: {stderr:?}"
    );
    assert!(
        !stderr.contains("panicked") && !stderr.contains("stack backtrace"),
        "internal compiler details leaked into a driver error: {stderr:?}"
    );
}

// The `--edition` option selects an explicit language profile for the whole
// invocation: `m1` is the default and `m2` is accepted, both build the same
// program while the M2 profile shares the M1 rules, and every other spelling
// is a usage error.

#[test]
fn edition_option_selects_a_profile() {
    let dir = TempDir::new("cli-edition");
    let source = write_source(&dir, "hello.rf", "fn main() {\n    print(\"hello\");\n}\n");

    // Both values are accepted before or after the input path, and each
    // builds the file the default build accepts.
    for edition in ["m1", "m2"] {
        let option = format!("--edition={edition}");
        for args in [
            vec!["build", &source, option.as_str()],
            vec!["build", option.as_str(), &source],
        ] {
            let run = reef(&dir, &args);
            if supported() {
                assert_eq!(run.status, 0, "{args:?}: {}", run.err());
                assert_eq!(run.out(), "", "{args:?}: a build wrote to stdout");
                assert_eq!(run.err(), "", "{args:?}: a build wrote to stderr");
                assert_prints_hello(&dir, "a.out");
                fs::remove_file(dir.join("a.out")).expect("remove a.out");
            } else {
                assert_driver_error(&run, "unsupported host");
            }
        }
    }

    // Unknown, empty and repeated values are usage errors, and the bare
    // option names the expected spelling.
    assert_usage_error(
        &dir,
        &["build", &source, "--edition=m3"],
        "unknown edition `m3` (expected `m1` or `m2`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "--edition=", &source],
        "unknown edition `` (expected `m1` or `m2`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "--edition"],
        "missing value for `--edition` (use `--edition=m1|m2`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "--edition=m1", "--edition=m2"],
        "option `--edition` given more than once",
        BUILD_USAGE,
    );
    assert!(
        !dir.join("a.out").exists(),
        "a rejected option created a.out"
    );

    // The edition reaches the parser: a trailing comma in a call argument
    // list is rejected in the default M1 build and accepted with
    // `--edition=m2`, and the same source stays rejected with `--edition=m1`.
    let comma = write_source(&dir, "comma.rf", "fn main() {\n    print(1,);\n}\n");
    let m1 = reef(&dir, &["build", &comma]);
    assert_eq!(m1.status, 1, "M1 should reject a trailing comma");
    assert!(m1.err().contains("error[E0201]"), "{}", m1.err());
    let m1_flag = reef(&dir, &["build", &comma, "--edition=m1"]);
    assert_eq!(m1_flag.status, 1, "explicit M1 should reject it too");
    assert_eq!(m1_flag.err(), m1.err());
    let m2 = reef(&dir, &["build", &comma, "--edition=m2", "-o", "prog"]);
    if supported() {
        assert_eq!(
            m2.status,
            0,
            "M2 should accept a trailing comma: {}",
            m2.err()
        );
        assert_eq!(m2.out(), "");
        assert_eq!(m2.err(), "");
        assert_eq!(run_program(&dir.join("prog")).out(), "1\n");
    } else {
        assert_driver_error(&m2, "unsupported host");
    }

    // The edition reaches the parser's semicolon rule too: `return 1 }`
    // without the semicolon builds under M1 and is rejected under M2 at the
    // closing brace.
    let semi = write_source(
        &dir,
        "semi.rf",
        "fn f() -> Int {\n    return 1\n}\nfn main() {\n    print(f());\n}\n",
    );
    let semi_m2 = reef(&dir, &["build", &semi, "--edition=m2", "-o", "semi.out"]);
    assert_eq!(semi_m2.status, 1, "M2 should reject an omitted semicolon");
    assert!(semi_m2.err().contains("error[E0201]"), "{}", semi_m2.err());
    assert!(
        semi_m2.err().contains("write `;` after the `return`"),
        "{}",
        semi_m2.err()
    );
    assert!(!dir.join("semi.out").exists());
    let semi_m1 = reef(&dir, &["build", &semi, "-o", "semi.out"]);
    if supported() {
        assert_eq!(
            semi_m1.status,
            0,
            "M1 keeps accepting the omitted semicolon: {}",
            semi_m1.err()
        );
        assert_eq!(run_program(&dir.join("semi.out")).out(), "1\n");
    } else {
        assert_driver_error(&semi_m1, "unsupported host");
    }

    // The edition reaches the comparison rule too: `1 < 2 == true` builds
    // under M1 as `(1 < 2) == true` and is rejected under M2 with E0206 at
    // the second comparison operator.
    let chained = write_source(
        &dir,
        "chained.rf",
        "fn main() {\n    let x = 1 < 2 == true;\n    print(x);\n}\n",
    );
    let chained_m2 = reef(
        &dir,
        &["build", &chained, "--edition=m2", "-o", "chained.out"],
    );
    assert_eq!(
        chained_m2.status, 1,
        "M2 should reject a chained comparison"
    );
    assert!(
        chained_m2.err().contains("error[E0206]"),
        "{}",
        chained_m2.err()
    );
    assert!(
        chained_m2.err().contains("group the inner comparison"),
        "{}",
        chained_m2.err()
    );
    assert!(!dir.join("chained.out").exists());
    let chained_m1 = reef(&dir, &["build", &chained, "-o", "chained.out"]);
    if supported() {
        assert_eq!(
            chained_m1.status,
            0,
            "M1 keeps the left-associated comparison: {}",
            chained_m1.err()
        );
        assert_eq!(run_program(&dir.join("chained.out")).out(), "true\n");
    } else {
        assert_driver_error(&chained_m1, "unsupported host");
    }

    // The edition reaches the checker's binding rule too: a `let` that
    // reuses a name in the same block builds under M1 and is rejected under
    // M2 with E1009 at the second name.
    let duplicate = write_source(
        &dir,
        "duplicate.rf",
        "fn main() {\n    let x = 1;\n    let x = 2;\n    print(x);\n}\n",
    );
    let duplicate_m2 = reef(
        &dir,
        &["build", &duplicate, "--edition=m2", "-o", "duplicate.out"],
    );
    assert_eq!(
        duplicate_m2.status, 1,
        "M2 should reject the duplicate binding"
    );
    assert!(
        duplicate_m2.err().contains("error[E1009]"),
        "{}",
        duplicate_m2.err()
    );
    assert!(
        duplicate_m2
            .err()
            .contains("is already declared in this block"),
        "{}",
        duplicate_m2.err()
    );
    assert!(!dir.join("duplicate.out").exists());
    let duplicate_m1 = reef(&dir, &["build", &duplicate, "-o", "duplicate.out"]);
    if supported() {
        assert_eq!(
            duplicate_m1.status,
            0,
            "M1 keeps accepting the rebinding: {}",
            duplicate_m1.err()
        );
        assert_eq!(run_program(&dir.join("duplicate.out")).out(), "2\n");
    } else {
        assert_driver_error(&duplicate_m1, "unsupported host");
    }

    // The edition reaches the checker's discard rule too: a call to a
    // value-returning function used as a statement builds under M1 and is
    // rejected under M2 with E1112 at the call.
    let discarded = write_source(
        &dir,
        "discarded.rf",
        "fn one() -> Int { 1 }\nfn main() {\n    one();\n    print(1);\n}\n",
    );
    let discarded_m2 = reef(
        &dir,
        &["build", &discarded, "--edition=m2", "-o", "discarded.out"],
    );
    assert_eq!(
        discarded_m2.status, 1,
        "M2 should reject the discarded value"
    );
    assert!(
        discarded_m2.err().contains("error[E1112]"),
        "{}",
        discarded_m2.err()
    );
    assert!(
        discarded_m2
            .err()
            .contains("value of type `Int` is discarded here"),
        "{}",
        discarded_m2.err()
    );
    assert!(
        discarded_m2
            .err()
            .contains("bind the value with `let`, print it with `print(...)`"),
        "{}",
        discarded_m2.err()
    );
    assert!(!dir.join("discarded.out").exists());
    let discarded_m1 = reef(&dir, &["build", &discarded, "-o", "discarded.out"]);
    if supported() {
        assert_eq!(
            discarded_m1.status,
            0,
            "M1 keeps accepting the discarded value: {}",
            discarded_m1.err()
        );
        assert_eq!(run_program(&dir.join("discarded.out")).out(), "1\n");
    } else {
        assert_driver_error(&discarded_m1, "unsupported host");
    }

    // The edition reaches the value `if` rule too: the delivery example
    // parses and builds under M2 only, printing 0 then 10; M1 rejects the
    // same source at the `if` as syntax. Under M2 the missing-else and
    // branch-type counterexamples are rejected with E1113 and E1114.
    let fee = write_source(
        &dir,
        "fee.rf",
        "fn fee(vip: Bool) -> Int {\n    if vip { 0 } else { 10 }\n}\nfn main() {\n    print(fee(true));\n    print(fee(false));\n}\n",
    );
    let fee_m2 = reef(&dir, &["build", &fee, "--edition=m2", "-o", "fee.out"]);
    if supported() {
        assert_eq!(
            fee_m2.status,
            0,
            "M2 should build the value if: {}",
            fee_m2.err()
        );
        assert_eq!(fee_m2.out(), "");
        assert_eq!(fee_m2.err(), "");
        assert_eq!(run_program(&dir.join("fee.out")).out(), "0\n10\n");
    } else {
        assert_driver_error(&fee_m2, "unsupported host");
    }
    fs::remove_file(dir.join("fee.out")).ok();
    // Under M1 the same source parses `if` as a statement, so `fee` has no
    // tail value and the checker rejects it with E1107.
    let fee_m1 = reef(&dir, &["build", &fee, "-o", "fee.out"]);
    assert_eq!(fee_m1.status, 1, "M1 should reject if as a value");
    assert!(fee_m1.err().contains("error[E1107]"), "{}", fee_m1.err());
    assert!(!dir.join("fee.out").exists());

    let missing_else = write_source(
        &dir,
        "missing_else.rf",
        "fn main() {\n    let x = if true { 1 };\n    print(x);\n}\n",
    );
    let missing_else_m2 = reef(
        &dir,
        &[
            "build",
            &missing_else,
            "--edition=m2",
            "-o",
            "missing_else.out",
        ],
    );
    assert_eq!(
        missing_else_m2.status, 1,
        "M2 should reject a value if without else"
    );
    assert!(
        missing_else_m2.err().contains("error[E1113]"),
        "{}",
        missing_else_m2.err()
    );
    assert!(
        missing_else_m2.err().contains("missing an `else` branch"),
        "{}",
        missing_else_m2.err()
    );
    assert!(!dir.join("missing_else.out").exists());

    let branch_type = write_source(
        &dir,
        "branch_type.rf",
        "fn main() {\n    let x = if true { 1 } else { false };\n    print(x);\n}\n",
    );
    let branch_type_m2 = reef(
        &dir,
        &[
            "build",
            &branch_type,
            "--edition=m2",
            "-o",
            "branch_type.out",
        ],
    );
    assert_eq!(
        branch_type_m2.status, 1,
        "M2 should reject a branch of another type"
    );
    assert!(
        branch_type_m2.err().contains("error[E1114]"),
        "{}",
        branch_type_m2.err()
    );
    assert!(
        branch_type_m2
            .err()
            .contains("`if` branch has type `Bool`, expected `Int`"),
        "{}",
        branch_type_m2.err()
    );
    assert!(!dir.join("branch_type.out").exists());

    // The edition reaches the explicit discard statement too: under M2
    // `discard one();` builds and prints 1, while M1 rejects the same
    // source as syntax; a unit expression after `discard` is E1105 under
    // M2, and a program naming a function `discard` builds under M1 and is
    // rejected under M2 with E0201 at the reserved word.
    let explicit = write_source(
        &dir,
        "explicit.rf",
        "fn one() -> Int { 1 }\nfn main() {\n    discard one();\n    print(1);\n}\n",
    );
    let explicit_m2 = reef(
        &dir,
        &["build", &explicit, "--edition=m2", "-o", "explicit.out"],
    );
    if supported() {
        assert_eq!(
            explicit_m2.status,
            0,
            "M2 should build the explicit discard: {}",
            explicit_m2.err()
        );
        assert_eq!(explicit_m2.out(), "");
        assert_eq!(explicit_m2.err(), "");
        assert_eq!(run_program(&dir.join("explicit.out")).out(), "1\n");
    } else {
        assert_driver_error(&explicit_m2, "unsupported host");
    }
    fs::remove_file(dir.join("explicit.out")).ok();
    let explicit_m1 = reef(&dir, &["build", &explicit, "-o", "explicit.out"]);
    assert_eq!(explicit_m1.status, 1, "M1 should reject discard statement");
    assert!(
        explicit_m1.err().contains("error[E0201]"),
        "{}",
        explicit_m1.err()
    );
    assert!(!dir.join("explicit.out").exists());

    let discard_unit = write_source(
        &dir,
        "discard_unit.rf",
        "fn g() { }\nfn main() {\n    discard g();\n}\n",
    );
    let discard_unit_m2 = reef(
        &dir,
        &[
            "build",
            &discard_unit,
            "--edition=m2",
            "-o",
            "discard_unit.out",
        ],
    );
    assert_eq!(discard_unit_m2.status, 1, "M2 should reject a unit discard");
    assert!(
        discard_unit_m2.err().contains("error[E1105]"),
        "{}",
        discard_unit_m2.err()
    );
    assert!(
        discard_unit_m2
            .err()
            .contains("there is no value for `discard` to consume"),
        "{}",
        discard_unit_m2.err()
    );
    assert!(!dir.join("discard_unit.out").exists());

    let reserved = write_source(
        &dir,
        "reserved.rf",
        "fn discard() {}\nfn main() {\n    discard();\n}\n",
    );
    let reserved_m2 = reef(
        &dir,
        &["build", &reserved, "--edition=m2", "-o", "reserved.out"],
    );
    assert_eq!(
        reserved_m2.status, 1,
        "M2 should reject discard as a function name"
    );
    assert!(
        reserved_m2.err().contains("error[E0201]"),
        "{}",
        reserved_m2.err()
    );
    assert!(
        reserved_m2.err().contains("found reserved word `discard`"),
        "{}",
        reserved_m2.err()
    );
    assert!(!dir.join("reserved.out").exists());
    let reserved_m1 = reef(&dir, &["build", &reserved, "-o", "reserved.out"]);
    if supported() {
        assert_eq!(
            reserved_m1.status,
            0,
            "M1 keeps discard an ordinary name: {}",
            reserved_m1.err()
        );
    } else {
        assert_driver_error(&reserved_m1, "unsupported host");
    }
    fs::remove_file(dir.join("reserved.out")).ok();

    // The edition reaches the value block rule too: under M2 a block is an
    // expression whose tail is its value and builds, while the same source is
    // rejected under M1 as syntax; a value block with no tail is E1105.
    let value_block = write_source(
        &dir,
        "value_block.rf",
        "fn main() {\n    let x = { let y = 1; y + 1 };\n    print(x);\n}\n",
    );
    let value_block_m2 = reef(
        &dir,
        &[
            "build",
            &value_block,
            "--edition=m2",
            "-o",
            "value_block.out",
        ],
    );
    if supported() {
        assert_eq!(
            value_block_m2.status,
            0,
            "M2 should build the value block: {}",
            value_block_m2.err()
        );
        assert_eq!(value_block_m2.out(), "");
        assert_eq!(value_block_m2.err(), "");
        assert_eq!(run_program(&dir.join("value_block.out")).out(), "2\n");
    } else {
        assert_driver_error(&value_block_m2, "unsupported host");
    }
    fs::remove_file(dir.join("value_block.out")).ok();
    let value_block_m1 = reef(&dir, &["build", &value_block, "-o", "value_block.out"]);
    assert_eq!(value_block_m1.status, 1, "M1 should reject the value block");
    assert!(
        value_block_m1.err().contains("error[E0201]"),
        "{}",
        value_block_m1.err()
    );
    assert!(!dir.join("value_block.out").exists());

    let unit_block = write_source(
        &dir,
        "unit_block.rf",
        "fn main() {\n    let x = { };\n    print(x);\n}\n",
    );
    let unit_block_m2 = reef(
        &dir,
        &["build", &unit_block, "--edition=m2", "-o", "unit_block.out"],
    );
    assert_eq!(
        unit_block_m2.status, 1,
        "M2 should reject a unit block in a value position"
    );
    assert!(
        unit_block_m2.err().contains("error[E1105]"),
        "{}",
        unit_block_m2.err()
    );
    assert!(
        unit_block_m2.err().contains("the block produces no value"),
        "{}",
        unit_block_m2.err()
    );
    assert!(!dir.join("unit_block.out").exists());

    // The edition reaches the grouping rule too: under M2 parentheses affect
    // grouping only (RFC 0007 REQ-011), so a parenthesised print statement
    // and a parenthesised string print argument both build and run, while
    // the M1 build rejects the same source with E0202 and E1109.
    let grouped = write_source(
        &dir,
        "grouped.rf",
        "fn main() {\n    (print(1));\n    print((\"x\"));\n    ((print(\"y\")));\n}\n",
    );
    let grouped_m2 = reef(
        &dir,
        &["build", &grouped, "--edition=m2", "-o", "grouped.out"],
    );
    if supported() {
        assert_eq!(
            grouped_m2.status,
            0,
            "M2 should build the grouped calls: {}",
            grouped_m2.err()
        );
        assert_eq!(grouped_m2.out(), "");
        assert_eq!(grouped_m2.err(), "");
        assert_eq!(run_program(&dir.join("grouped.out")).out(), "1\nx\ny\n");
    } else {
        assert_driver_error(&grouped_m2, "unsupported host");
    }
    fs::remove_file(dir.join("grouped.out")).ok();
    let grouped_m1 = reef(&dir, &["build", &grouped, "-o", "grouped.out"]);
    assert_eq!(
        grouped_m1.status, 1,
        "M1 should reject the grouped print statement"
    );
    assert!(
        grouped_m1.err().contains("error[E0202]"),
        "{}",
        grouped_m1.err()
    );
    assert!(!dir.join("grouped.out").exists());

    // The edition reaches the record rule too (RFC 0006 REQ-001): under M2
    // a record declaration, named construction and field projection build
    // and run, while M1 rejects the declaration as syntax and rejects
    // field projection with E0101 at the dot. M2 rejects a missing field
    // with E1115 and a same-shaped impostor with E1101.
    let records = write_source(
        &dir,
        "records.rf",
        concat!(
            "record Pair { left: Int, right: Int }\n",
            "fn swap(p: Pair) -> Pair { Pair(left: p.right, right: p.left) }\n",
            "fn main() {\n",
            "    let p = Pair(left: 3, right: 4);\n",
            "    let q = swap(p);\n",
            "    print(q.left);\n",
            "    print(p.left);\n",
            "}\n",
        ),
    );
    let records_m2 = reef(
        &dir,
        &["build", &records, "--edition=m2", "-o", "records.out"],
    );
    if supported() {
        assert_eq!(
            records_m2.status,
            0,
            "M2 should build the record program: {}",
            records_m2.err()
        );
        assert_eq!(records_m2.out(), "");
        assert_eq!(records_m2.err(), "");
        assert_eq!(run_program(&dir.join("records.out")).out(), "4\n3\n");
    } else {
        assert_driver_error(&records_m2, "unsupported host");
    }
    fs::remove_file(dir.join("records.out")).ok();
    let records_m1 = reef(&dir, &["build", &records, "-o", "records.out"]);
    assert_eq!(records_m1.status, 1, "M1 should reject the record program");
    assert!(
        records_m1.err().contains("error[E0101]"),
        "{}",
        records_m1.err()
    );
    assert!(!dir.join("records.out").exists());
    let record_only_m1 = write_source(
        &dir,
        "record_only.rf",
        "record Point { x: Int }\nfn main() { }\n",
    );
    let record_only_run = reef(&dir, &["build", &record_only_m1, "-o", "record_only.out"]);
    assert_eq!(record_only_run.status, 1, "M1 should reject record syntax");
    assert!(
        record_only_run.err().contains("error[E0201]"),
        "{}",
        record_only_run.err()
    );

    // The edition reaches closed sums and `match` (RFC 0006 REQ-002 to
    // REQ-005): under M2 a variant match builds, while M1 rejects `variant`
    // at top level with E0201, and M2 rejects a non-exhaustive match with
    // E1124 and a redundant arm with E1123.
    let sums = write_source(
        &dir,
        "sums.rf",
        concat!(
            "variant Signal { On, Off }\n",
            "fn read(s: Signal) -> Int { match s { Signal::On => { 1 }, Signal::Off => { 0 } } }\n",
            "fn main() { print(read(Signal::On)); }\n",
        ),
    );
    let sums_m2 = reef(&dir, &["build", &sums, "--edition=m2", "-o", "sums.out"]);
    if supported() {
        assert_eq!(sums_m2.status, 0, "M2 variant build: {}", sums_m2.err());
        assert_eq!(run_program(&dir.join("sums.out")).out(), "1\n");
        fs::remove_file(dir.join("sums.out")).ok();
    } else {
        assert_driver_error(&sums_m2, "unsupported host");
    }
    let sums_m1 = reef(&dir, &["build", &sums, "--edition=m1", "-o", "sums.out"]);
    assert_eq!(sums_m1.status, 1, "M1 should reject variant syntax");
    assert!(sums_m1.err().contains("error[E0201]"), "{}", sums_m1.err());
    assert!(!dir.join("sums.out").exists());

    let nonex = write_source(
        &dir,
        "nonex.rf",
        "variant Signal { On, Off }\nfn main() { let s = Signal::On; match s { Signal::On => { 1 } } }\n",
    );
    let nonex_m2 = reef(&dir, &["build", &nonex, "--edition=m2", "-o", "nonex.out"]);
    assert_eq!(nonex_m2.status, 1);
    assert!(
        nonex_m2.err().contains("error[E1124]"),
        "{}",
        nonex_m2.err()
    );

    let dot_m1 = write_source(
        &dir,
        "dot.rf",
        "fn main() {\n    let p = 1;\n    print(p.x);\n}\n",
    );
    let dot_m1_run = reef(&dir, &["build", &dot_m1, "-o", "dot.out"]);
    assert_eq!(dot_m1_run.status, 1, "M1 should reject the dot token");
    assert!(
        dot_m1_run.err().contains("error[E0101]"),
        "{}",
        dot_m1_run.err()
    );

    let missing_field = write_source(
        &dir,
        "missing_field.rf",
        "record Point { x: Int, y: Int }\nfn main() { let p = Point(x: 1); }\n",
    );
    let missing_field_m2 = reef(
        &dir,
        &[
            "build",
            &missing_field,
            "--edition=m2",
            "-o",
            "missing_field.out",
        ],
    );
    assert_eq!(
        missing_field_m2.status, 1,
        "M2 should reject a missing record field"
    );
    assert!(
        missing_field_m2.err().contains("error[E1115]"),
        "{}",
        missing_field_m2.err()
    );
    assert!(
        missing_field_m2
            .err()
            .contains("missing field `y` in `Point`"),
        "{}",
        missing_field_m2.err()
    );
    assert!(!dir.join("missing_field.out").exists());
}

/// Asserts that `run` built `output` successfully: on the supported host the
/// build exits 0 with silent streams and leaves the executable, and on any
/// other host the only acceptable outcome is the unsupported-host driver
/// error. A negative assertion that only excludes E0204 could also pass on a
/// crash or a failed backend, so every accepted nesting control goes through
/// this check.
fn assert_build_accepted(dir: &TempDir, label: &str, output: &str, run: &Run) {
    if supported() {
        assert_eq!(run.status, 0, "{label}: stderr:\n{}", run.err());
        assert_eq!(run.out(), "", "{label}: a successful build wrote to stdout");
        assert_eq!(run.err(), "", "{label}: a successful build wrote to stderr");
        assert!(
            dir.join(output).is_file(),
            "{label}: a successful build wrote no output {output}"
        );
    } else {
        assert_driver_error(run, "unsupported host");
    }
}

/// Builds and runs `path`, requiring status 0 and `hello` output.
fn assert_prints_hello(dir: &TempDir, path: &str) {
    let run = run_program(&dir.join(path));
    assert_eq!(run.status, 0, "running {path} failed:\n{}", run.err());
    assert_eq!(run.out(), "hello\n");
    assert_eq!(run.err(), "");
}

// REQ-080: help and version output, and the build usage.

#[test]
fn req_080_help_and_version() {
    let dir = TempDir::new("cli-help");

    let help = reef(&dir, &["--help"]);
    assert_eq!(help.status, 0);
    assert_eq!(help.err(), "");
    assert_eq!(help.out(), format!("{TOP_USAGE}\n"));

    let version = reef(&dir, &["--version"]);
    assert_eq!(version.status, 0);
    assert_eq!(version.err(), "");
    assert_eq!(
        version.out(),
        format!("reef {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(version.out().lines().count(), 1);
    assert!(version.out().starts_with("reef "));

    let build_help = reef(&dir, &["build", "--help"]);
    assert_eq!(build_help.status, 0);
    assert_eq!(build_help.err(), "");
    assert_eq!(build_help.out(), format!("{BUILD_USAGE}\n"));

    // REQ-089: an argument after --help or --version is not ignored.
    assert_usage_error(
        &dir,
        &["--version", "--bogus"],
        "unexpected argument `--bogus`",
        TOP_USAGE,
    );
    assert_usage_error(
        &dir,
        &["--help", "extra"],
        "unexpected argument `extra`",
        TOP_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "--help", "--bogus"],
        "unexpected argument `--bogus`",
        BUILD_USAGE,
    );

    // With no arguments, `reef` is a usage error (REQ-085).
    assert_usage_error(&dir, &[], "missing subcommand", TOP_USAGE);

    assert_eq!(dir.entries(), Vec::<String>::new());
}

// REQ-081: output path handling, including default `a.out` and `-o<path>`.

#[test]
fn req_081_output_path() {
    require_linux!();
    let dir = TempDir::new("cli-output");
    let input = copy_fixture(&dir, "hello.rf");

    // Omitted `-o` writes `a.out` in the current directory.
    let run = reef(&dir, &["build", &input]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(run.err(), "");
    assert!(
        dir.join("a.out").is_file(),
        "default output a.out is missing"
    );
    assert_prints_hello(&dir, "a.out");
    fs::remove_file(dir.join("a.out")).expect("remove a.out");

    // `-o <path>` after the input path.
    build_ok(&dir, &input, "after");
    assert_prints_hello(&dir, "after");

    // `-o <path>` before the input path.
    let run = reef(&dir, &["build", "-o", "before", &input]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(run.err(), "");
    assert_prints_hello(&dir, "before");

    // `-o<path>` concatenated, before and after the input path.
    let run = reef(&dir, &["build", &input, "-oattached"]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_prints_hello(&dir, "attached");
    let run = reef(&dir, &["build", "-oattached2", &input]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_prints_hello(&dir, "attached2");

    // Options and the input path may be interleaved.
    let run = reef(
        &dir,
        &["build", "--error-format=text", &input, "-o", "interleaved"],
    );
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_prints_hello(&dir, "interleaved");

    // `--` followed by exactly one path supplies the input path.
    let run = reef(&dir, &["build", "-o", "afterdashdash", "--", &input]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_prints_hello(&dir, "afterdashdash");

    // The input path string is used verbatim in diagnostics and traps.
    fs::create_dir(dir.join("sub")).expect("create sub directory");
    fs::copy(
        fixtures().join("err_type_mismatch.rf"),
        dir.join("sub").join("bad.rf"),
    )
    .expect("copy invalid fixture");
    let bad = reef(&dir, &["build", "sub/bad.rf", "-o", "badout"]);
    assert_eq!(bad.status, 1);
    assert_eq!(bad.out(), "");
    assert!(
        bad.err().starts_with("sub/bad.rf:3:19: error[E1101]: "),
        "diagnostic does not use the input path verbatim: {:?}",
        bad.err()
    );
    assert!(
        !dir.join("badout").exists(),
        "failed build created its output"
    );

    fs::copy(
        fixtures().join("div_zero.rf"),
        dir.join("sub").join("trap.rf"),
    )
    .expect("copy trap fixture");
    let built = reef(&dir, &["build", "sub/trap.rf", "-o", "trap"]);
    assert_eq!(built.status, 0, "stderr: {}", built.err());
    let trapped = run_program(&dir.join("trap"));
    assert_eq!(trapped.status, 70);
    assert_eq!(trapped.out(), "before\n");
    assert_eq!(
        trapped.err(),
        "error: runtime trap: division by zero at sub/trap.rf:5:13\n"
    );

    // Output inside an existing subdirectory leaves its temporaries there
    // only for the duration of the link.
    let sub_out = reef(&dir, &["build", &input, "-o", "sub/inner"]);
    assert_eq!(sub_out.status, 0, "stderr: {}", sub_out.err());
    assert_prints_hello(&dir, "sub/inner");
    assert_eq!(
        names(&dir.join("sub")),
        vec!["bad.rf", "inner", "trap.rf"]
            .into_iter()
            .map(String::from)
            .collect::<Vec<String>>()
    );
    for name in dir.entries() {
        assert!(
            !name.starts_with('.') && !name.ends_with(".o"),
            "a temporary file was left behind: {name}"
        );
    }
}

// REQ-070, REQ-081: a failed build never creates or modifies the output.

#[test]
fn failed_build_leaves_output_untouched() {
    let dir = TempDir::new("cli-untouched");
    let bad = copy_fixture(&dir, "err_type_mismatch.rf");

    // Without an existing file, a failed build creates nothing.
    let run = build(&dir, &bad, "prog");
    assert_eq!(run.status, 1);
    assert_eq!(run.out(), "");
    assert!(run.err().contains("error[E1101]"), "{}", run.err());
    assert!(!dir.join("prog").exists(), "failed build created `prog`");
    assert_eq!(dir.entries(), vec!["err_type_mismatch.rf"]);

    // With an existing file, a failed build leaves it byte for byte alone.
    fs::write(dir.join("prog"), b"previous output\n").expect("write sentinel output");
    let run = build(&dir, &bad, "prog");
    assert_eq!(run.status, 1);
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("err_type_mismatch.rf:3:19: error[E1101]: "),
        "{}",
        run.err()
    );
    assert_eq!(
        fs::read(dir.join("prog")).expect("read sentinel output"),
        b"previous output\n"
    );
    assert_eq!(dir.entries(), vec!["err_type_mismatch.rf", "prog"]);

    // On a supported host a *successful* build replaces the output, and a
    // later failed build (here: failed link) leaves the successful one.
    if supported() {
        let hello = copy_fixture(&dir, "hello.rf");
        build_ok(&dir, &hello, "prog");
        assert_prints_hello(&dir, "prog");

        let failed = build(&dir, &bad, "prog");
        assert_eq!(failed.status, 1);
        assert_prints_hello(&dir, "prog");

        let empty_bin = TempDir::new("cli-untouched-empty-bin");
        let path = empty_bin.path().to_str().expect("PATH is UTF-8");
        let unlinkable = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", path)]);
        assert_eq!(unlinkable.status, 1);
        assert_eq!(unlinkable.out(), "");
        assert!(
            unlinkable
                .err()
                .starts_with("error: failed to run the system linker driver `cc`"),
            "{}",
            unlinkable.err()
        );
        assert_prints_hello(&dir, "prog");
        assert_eq!(
            dir.entries(),
            vec!["err_type_mismatch.rf", "hello.rf", "prog"]
        );
    }
}

// REQ-082: `--error-format` selects text or JSON diagnostics.

#[test]
fn req_082_error_format_option() {
    let dir = TempDir::new("cli-format");
    let input = copy_fixture(&dir, "err_type_mismatch.rf");

    let text = reef(&dir, &["build", &input]);
    assert_eq!(text.status, 1);
    assert_eq!(text.out(), "");
    let text_lines: Vec<&str> = text.err().lines().collect();
    assert_eq!(text_lines.len(), 3, "stderr: {:?}", text.err());
    assert!(
        text_lines[0].starts_with("err_type_mismatch.rf:3:19: error[E1101]: "),
        "{}",
        text_lines[0]
    );
    assert!(text_lines[1].starts_with("  = reason: "));
    assert!(text_lines[2].starts_with("  = help: "));

    // `--error-format=text` is the default, before or after the input.
    let before = reef(&dir, &["build", "--error-format=text", &input]);
    assert_eq!(before.status, 1);
    assert_eq!(before.err(), text.err());
    let after = reef(&dir, &["build", &input, "--error-format=text"]);
    assert_eq!(after.status, 1);
    assert_eq!(after.err(), text.err());

    // `--error-format=json` before and after the input produces the same
    // single JSON line.
    let json_after = reef(&dir, &["build", &input, "--error-format=json"]);
    assert_eq!(json_after.status, 1);
    assert_eq!(json_after.out(), "");
    let json_before = reef(&dir, &["build", "--error-format=json", &input]);
    assert_eq!(json_before.status, 1);
    assert_eq!(json_before.err(), json_after.err());
    let json = json_after.err();
    assert!(json.ends_with('\n'), "JSON diagnostic has no final newline");
    assert_eq!(
        json.matches('\n').count(),
        1,
        "JSON must be one line: {json:?}"
    );
    assert!(
        json.starts_with(concat!(
            "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E1101\",",
            "\"file\":\"err_type_mismatch.rf\",\"line\":3,\"column\":19,"
        )),
        "JSON diagnostic: {json:?}"
    );
    assert!(json.contains("\"message\":\"type mismatch: expected `Bool`, found `Int`\""));
    assert!(!json.contains("  = reason: "));

    // The option applies to every diagnostic of the build, whatever stage
    // produced it.
    let lex_input = write_source(&dir, "lex.rf", "fn main() {\n    @\n}\n");
    let lex = reef(&dir, &["build", "--error-format=json", &lex_input]);
    assert_eq!(lex.status, 1);
    assert_eq!(lex.out(), "");
    assert!(
        lex.err().starts_with(concat!(
            "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E0101\",",
            "\"file\":\"lex.rf\",\"line\":2,\"column\":5,"
        )),
        "JSON lexer diagnostic: {:?}",
        lex.err()
    );
    assert_eq!(lex.err().matches('\n').count(), 1);

    let parse_input = write_source(&dir, "parse.rf", "fn main( {\n}\n");
    let parse = reef(&dir, &["build", &parse_input, "--error-format=json"]);
    assert_eq!(parse.status, 1);
    assert_eq!(parse.out(), "");
    assert!(
        parse.err().starts_with(concat!(
            "{\"diagnostics\":[{\"severity\":\"error\",\"code\":\"E0201\",",
            "\"file\":\"parse.rf\",\"line\":1,\"column\":10,"
        )),
        "JSON parser diagnostic: {:?}",
        parse.err()
    );

    // Any other value for `--error-format` is a usage error.
    assert_usage_error(
        &dir,
        &["build", &input, "--error-format=yaml"],
        "unknown error format `yaml` (expected `text` or `json`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "--error-format=", &input],
        "unknown error format `` (expected `text` or `json`)",
        BUILD_USAGE,
    );
    assert!(!dir.join("a.out").exists(), "failed build created a.out");
}

// REQ-084: a build never executes the program it compiles.

#[test]
fn req_084_build_does_not_execute_program() {
    require_linux!();
    let dir = TempDir::new("cli-noexec");
    let source = concat!(
        "fn main() {\n",
        "    print(\"EXECUTED-DURING-BUILD\");\n",
        "}\n",
    );
    let input = write_source(&dir, "marker.rf", source);
    let run = build(&dir, &input, "marker");
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "", "the build printed the program's output");
    assert_eq!(run.err(), "");
    assert!(
        !run.out().contains("EXECUTED-DURING-BUILD"),
        "the build executed the compiled program"
    );
    assert_eq!(
        dir.entries(),
        vec!["marker".to_string(), "marker.rf".to_string()]
    );
    let run = run_program(&dir.join("marker"));
    assert_eq!(run.status, 0);
    assert_eq!(run.out(), "EXECUTED-DURING-BUILD\n");
    assert_eq!(run.err(), "");

    // A program that traps at run time still compiles successfully: the
    // compiler never runs it.
    let trap_input = copy_fixture(&dir, "div_zero.rf");
    let run = build(&dir, &trap_input, "trap");
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(run.err(), "");
    let run = run_program(&dir.join("trap"));
    assert_eq!(run.status, 70);
    assert_eq!(run.out(), "before\n");
    assert_eq!(
        run.err(),
        "error: runtime trap: division by zero at div_zero.rf:5:13\n"
    );
}

// REQ-084: a build never executes the linked product, even when the linker
// is a wrapper that produces a program with an observable side effect
// The `cc` stand-in compiles a small C program that writes a
// marker file at an absolute path outside the build directory when it runs,
// and writes the program to the partial output. A build that ran either the
// partial or the final output would create the marker; after the build the
// marker must not exist, and only running the output explicitly creates it.

#[cfg(unix)]
#[test]
fn req_084_build_does_not_execute_the_linked_program() {
    require_linux!();
    let dir = TempDir::new("cli-noexec-side-effect");
    let hello = copy_fixture(&dir, "hello.rf");
    let marker = dir.join("marker");
    let source_c = dir.join("flag.c");
    fs::write(
        &source_c,
        format!(
            "#include <stdio.h>\nint main(void) {{ FILE *f = fopen(\"{}\", \"w\"); if (f) {{ fputs(\"ran\\n\", f); fclose(f); }} puts(\"flag program\"); return 0; }}\n",
            marker.display()
        ),
    )
    .expect("write flag source");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // $1 is `-o`, $2 the partial output, $3 the object path: ignore the
    // object and compile the flag program with the real compiler instead, so
    // the linked product really would write the marker if anything executed
    // it. The stand-in uses an absolute path so it cannot call itself through
    // the PATH entry that reaches it.
    let real_cc = Command::new("sh")
        .arg("-c")
        .arg("command -v cc")
        .output()
        .expect("locate cc");
    let real_cc = String::from_utf8_lossy(&real_cc.stdout).trim().to_string();
    assert!(!real_cc.is_empty(), "no system cc found");
    write_executable_script(
        &cc,
        format!(
            "#!/bin/sh\nexec \"{}\" -o \"$2\" \"{}\"\n",
            real_cc,
            source_c.display()
        ),
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(run.err(), "");
    assert!(
        !marker.exists(),
        "the build executed the linked program: the marker file was created"
    );
    assert_eq!(dir.entries(), vec!["bin", "flag.c", "hello.rf", "prog"]);

    // Running the output by hand does create the marker.
    let run = run_program(&dir.join("prog"));
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "flag program\n");
    assert_eq!(run.err(), "");
    assert!(
        marker.exists(),
        "running the output did not create its marker file"
    );
    assert_eq!(fs::read_to_string(&marker).expect("read marker"), "ran\n");
}

// REQ-085: usage errors are reported before any stage runs, exit 2, and
// print `error: <message>` plus a usage line to standard error.

#[test]
fn req_085_usage_errors() {
    let dir = TempDir::new("cli-usage");
    let source = write_source(&dir, "hello.rf", "fn main() {\n    print(\"hello\");\n}\n");
    let before = dir.entries();

    // Top-level: no subcommand, unknown subcommand, unknown option.
    assert_usage_error(&dir, &[], "missing subcommand", TOP_USAGE);
    assert_usage_error(
        &dir,
        &["frobnicate"],
        "unknown subcommand `frobnicate`",
        TOP_USAGE,
    );
    assert_usage_error(&dir, &["buildx"], "unknown subcommand `buildx`", TOP_USAGE);
    assert_usage_error(&dir, &["--bogus"], "unknown option `--bogus`", TOP_USAGE);
    assert_usage_error(
        &dir,
        &["--error-format=json"],
        "unknown option `--error-format=json`",
        TOP_USAGE,
    );

    // Build: input path problems.
    assert_usage_error(&dir, &["build"], "missing input path", BUILD_USAGE);
    assert_usage_error(
        &dir,
        &["build", "-o", "prog"],
        "missing input path",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "a.rf", "b.rf"],
        "more than one input path",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "a.rf", "b.rf", "c.rf"],
        "more than one input path",
        BUILD_USAGE,
    );

    // Build: options and their values.
    assert_usage_error(
        &dir,
        &["build", &source, "--release"],
        "unknown option `--release`",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "--nope", &source],
        "unknown option `--nope`",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "-o"],
        "missing value for `-o`",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "-o", "--error-format=json", &source],
        "missing value for `-o`",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "-o", "x", "-o", "y"],
        "option `-o` given more than once",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "-ox", "-oy", &source],
        "option `-o` given more than once",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "--error-format=yaml"],
        "unknown error format `yaml` (expected `text` or `json`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", "--error-format=bogus", &source],
        "unknown error format `bogus` (expected `text` or `json`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &["build", &source, "--error-format"],
        "missing value for `--error-format` (use `--error-format=text|json`)",
        BUILD_USAGE,
    );
    assert_usage_error(
        &dir,
        &[
            "build",
            &source,
            "--error-format=text",
            "--error-format=json",
        ],
        "option `--error-format` given more than once",
        BUILD_USAGE,
    );

    // Build: `--` must be followed by exactly one input path.
    let after_dashdash = "`--` must be followed by exactly one input path";
    assert_usage_error(&dir, &["build", "--"], after_dashdash, BUILD_USAGE);
    assert_usage_error(
        &dir,
        &["build", "--", "a.rf", "b.rf"],
        after_dashdash,
        BUILD_USAGE,
    );
    assert_usage_error(&dir, &["build", "--", "-x"], after_dashdash, BUILD_USAGE);
    assert_usage_error(
        &dir,
        &["build", "a.rf", "--", "b.rf"],
        after_dashdash,
        BUILD_USAGE,
    );

    // Usage errors are detected before reading the input file: the option
    // errors win over the missing file, and no diagnostic is produced.
    assert_usage_error(
        &dir,
        &["build", "absent.rf", "--bad-option"],
        "unknown option `--bad-option`",
        BUILD_USAGE,
    );
    let no_input = reef(&dir, &["build", "absent.rf"]);
    assert_eq!(no_input.status, 1, "a non-usage error must exit 1");

    // `--error-format=json` does not turn usage errors into JSON diagnostics.
    assert_usage_error(
        &dir,
        &["build", "--error-format=json", "--release", &source],
        "unknown option `--release`",
        BUILD_USAGE,
    );

    // A single path after `--` is accepted as the input path.
    let accepted = reef(&dir, &["build", "--", "absent.rf"]);
    assert_eq!(
        accepted.status, 1,
        "`--` followed by one path is a valid command line"
    );
    assert!(
        accepted.err().starts_with("error: cannot read `absent.rf`"),
        "{}",
        accepted.err()
    );

    // No usage error created any file.
    assert_eq!(dir.entries(), before);
}

// REQ-086 and REQ-065: the four exit statuses of the compiler and the
// programs it builds.

#[test]
fn req_086_exit_statuses() {
    let dir = TempDir::new("cli-statuses");

    // 0: help and version.
    assert_eq!(reef(&dir, &["--help"]).status, 0);
    assert_eq!(reef(&dir, &["--version"]).status, 0);
    assert_eq!(reef(&dir, &["build", "--help"]).status, 0);

    // 1: a failed build with a diagnostic.
    let bad = copy_fixture(&dir, "err_type_mismatch.rf");
    let diagnostic = build(&dir, &bad, "bad");
    assert_eq!(diagnostic.status, 1);
    assert!(!dir.join("bad").exists());

    // 1: an unreadable input file.
    assert_eq!(reef(&dir, &["build", "absent.rf"]).status, 1);

    // 2: usage errors.
    assert_eq!(reef(&dir, &[]).status, 2);
    assert_eq!(reef(&dir, &["build"]).status, 2);
    assert_eq!(reef(&dir, &["build", "--release"]).status, 2);

    let hello = copy_fixture(&dir, "hello.rf");
    if supported() {
        // 0: a successful build.
        let built = build(&dir, &hello, "hello");
        assert_eq!(built.status, 0, "stderr: {}", built.err());
        let ran = run_program(&dir.join("hello"));
        assert_eq!(ran.status, 0);
        assert_eq!(ran.out(), "hello\n");

        // 1: a link failure.
        let empty_bin = TempDir::new("cli-statuses-empty-bin");
        let path = empty_bin.path().to_str().expect("PATH is UTF-8");
        let link_failure = reef_env(&dir, &["build", &hello, "-o", "nolink"], &[("PATH", path)]);
        assert_eq!(link_failure.status, 1);
        assert_eq!(link_failure.out(), "");
        assert!(!dir.join("nolink").exists());

        // 70: a compiled program that traps.
        let trap = copy_fixture(&dir, "div_zero.rf");
        let built = build(&dir, &trap, "trap");
        assert_eq!(built.status, 0, "stderr: {}", built.err());
        let trapped = run_program(&dir.join("trap"));
        assert_eq!(trapped.status, 70);
        assert_eq!(trapped.out(), "before\n");
        assert_eq!(
            trapped.err(),
            "error: runtime trap: division by zero at div_zero.rf:5:13\n"
        );
    } else {
        // On an unsupported host even a valid program is a failed build.
        let run = build(&dir, &hello, "hello");
        assert_eq!(run.status, 1);
        assert_eq!(run.out(), "");
        assert_eq!(
            run.err(),
            "error: unsupported host: Reef targets Linux x86-64 only\n"
        );
        assert!(!dir.join("hello").exists());
    }
}

// REQ-080, REQ-085, REQ-086: when the compiler cannot write its own output
// to standard error, the original exit status is kept; when it cannot write
// help or version output to standard output, the failure is a driver error
// with status 1 instead of a panic (REQ-078).

#[cfg(target_os = "linux")]
#[test]
fn compiler_stream_write_failures_keep_their_exit_statuses() {
    use std::process::Stdio;

    let dir = TempDir::new("cli-stream-failure");
    let bad = copy_fixture(&dir, "err_type_mismatch.rf");
    fs::write(dir.join("prog"), b"keep\n").expect("write sentinel output");

    let full = || {
        fs::File::options()
            .write(true)
            .open("/dev/full")
            .expect("open /dev/full")
    };

    // A usage error still exits 2 when its message cannot be written.
    let usage = Command::new(env!("CARGO_BIN_EXE_reef"))
        .current_dir(dir.path())
        .stderr(full())
        .output()
        .expect("run reef with a full standard error");
    assert_eq!(usage.status.code(), Some(2), "usage error exit status");
    assert!(usage.stdout.is_empty());

    // A driver error still exits 1 when its message cannot be written; the
    // input file is missing, so no source is read.
    let missing = Command::new(env!("CARGO_BIN_EXE_reef"))
        .current_dir(dir.path())
        .args(["build", "absent.rf"])
        .stderr(full())
        .output()
        .expect("run reef with a full standard error");
    assert_eq!(missing.status.code(), Some(1), "driver error exit status");
    assert!(missing.stdout.is_empty());

    // A text or JSON diagnostic still exits 1 and leaves an existing output
    // alone when standard error cannot take the diagnostic bytes.
    for extra in [None, Some("--error-format=json")] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_reef"));
        command
            .current_dir(dir.path())
            .args(["build", bad.as_str(), "-o", "prog"])
            .stderr(full());
        if let Some(extra) = extra {
            command.arg(extra);
        }
        let output = command
            .output()
            .expect("run reef with a full standard error");
        assert_eq!(
            output.status.code(),
            Some(1),
            "diagnostic exit status ({extra:?})"
        );
        assert!(output.stdout.is_empty());
        assert_eq!(
            fs::read(dir.join("prog")).expect("read sentinel output"),
            b"keep\n",
            "a diagnostic write failure changed the output ({extra:?})"
        );
        assert_eq!(dir.entries(), vec!["err_type_mismatch.rf", "prog"]);
    }

    // Help and version output that cannot be written is a driver error with
    // status 1: one line on standard error, no panic, no output file.
    for args in [vec!["--help"], vec!["--version"], vec!["build", "--help"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_reef"))
            .current_dir(dir.path())
            .args(&args)
            .stdout(full())
            .stdin(Stdio::null())
            .output()
            .expect("run reef with a full standard output");
        assert_eq!(
            output.status.code(),
            Some(1),
            "help/version write failure exit status for {args:?}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.starts_with("error: cannot write to standard output: "),
            "unexpected driver error for {args:?}: {stderr:?}"
        );
        assert_eq!(
            stderr.matches('\n').count(),
            1,
            "a driver error must be one line: {stderr:?}"
        );
        assert!(
            !stderr.contains("panicked"),
            "a write failure panicked: {stderr:?}"
        );
    }

    // A standard output opened read-only makes every write fail with EBADF.
    // Rust's buffered Stdout treats EBADF as success, so without the owned
    // descriptor path the three information commands would exit 0 with no
    // output; they must report a one-line driver error and exit 1 instead.
    let readonly = || {
        fs::File::options()
            .read(true)
            .open("/dev/null")
            .expect("open /dev/null read-only")
    };
    for args in [vec!["--help"], vec!["--version"], vec!["build", "--help"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_reef"))
            .current_dir(dir.path())
            .args(&args)
            .stdout(readonly())
            .stdin(Stdio::null())
            .output()
            .expect("run reef with a read-only standard output");
        assert_eq!(
            output.status.code(),
            Some(1),
            "read-only stdout exit status for {args:?}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.starts_with("error: cannot write to standard output: "),
            "unexpected driver error for {args:?}: {stderr:?}"
        );
        assert_eq!(
            stderr.matches('\n').count(),
            1,
            "a driver error must be one line: {stderr:?}"
        );
    }
    // A closed standard output (fd 1 closed before exec, `1>&-`): on Unix
    // the Rust runtime opens /dev/null on a closed standard descriptor at
    // process start, before main runs, so the compiler observes a writable
    // descriptor and the text goes to /dev/null; the three information
    // commands exit 0 and write nothing to standard error. REQ-080 states
    // this observation point; a descriptor that stays unusable (read-only)
    // is the driver error checked above.
    for args in [vec!["--help"], vec!["--version"], vec!["build", "--help"]] {
        let output = Command::new("sh")
            .arg("-c")
            .arg("exec \"$0\" \"$@\" 1>&-")
            .arg(env!("CARGO_BIN_EXE_reef"))
            .args(&args)
            .current_dir(dir.path())
            .output()
            .expect("run reef with fd 1 closed");
        assert_eq!(
            output.status.code(),
            Some(0),
            "fd 1 closed exit status for {args:?}: stderr {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            output.stderr.is_empty(),
            "fd 1 closed wrote to stderr for {args:?}: {:?}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(dir.entries(), vec!["err_type_mismatch.rf", "prog"]);
}

// REQ-080, REQ-086, REQ-087: a write to a regular file past RLIMIT_FSIZE
// raises SIGXFSZ, whose default action would terminate the compiler before
// its error handling and cleanup run. The compiler ignores SIGXFSZ at entry
// help output to a size-limited file is a driver error with
// status 1, a usage error keeps status 2 when stderr is size-limited, and a
// failed object write leaves the old output and no scratch directory.

#[cfg(target_os = "linux")]
#[test]
fn compiler_keeps_exit_codes_and_cleanup_under_a_file_size_limit() {
    use std::process::Stdio;
    let dir = TempDir::new("cli-fsize");
    let hello = copy_fixture(&dir, "hello.rf");
    fs::write(dir.join("prog"), b"old\n").expect("write sentinel output");

    let run_limited = |args: &[&str], stdout: fs::File, stderr: Option<fs::File>| {
        let mut command = Command::new("bash");
        command
            .arg("-c")
            .arg("ulimit -c 0; ulimit -f 0; exec \"$0\" \"$@\"")
            .arg(env!("CARGO_BIN_EXE_reef"))
            .args(args)
            .current_dir(dir.path())
            .stdout(stdout)
            .stdin(Stdio::null());
        if let Some(stderr) = stderr {
            command.stderr(stderr);
        } else {
            command.stderr(Stdio::piped());
        }
        command.output().expect("run reef under a file size limit")
    };

    // Help output to a size-limited regular file: driver error, exit 1.
    let out = fs::File::create(dir.join("help.out")).expect("create help.out");
    let output = run_limited(&["--help"], out, None);
    assert_eq!(
        output.status.code(),
        Some(1),
        "help write past RLIMIT_FSIZE must exit 1: {:?}, stderr {:?}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.starts_with("error: cannot write to standard output: "),
        "unexpected driver error: {stderr:?}"
    );
    assert_eq!(stderr.matches('\n').count(), 1, "{stderr:?}");

    // Usage error with a size-limited stderr: status 2 is kept.
    let err_file = fs::File::create(dir.join("usage.err")).expect("create usage.err");
    let output = run_limited(
        &[],
        fs::File::create(dir.join("usage.out")).expect("create"),
        Some(err_file),
    );
    assert_eq!(
        output.status.code(),
        Some(2),
        "usage error under a file size limit must keep status 2: {:?}",
        output.status
    );

    // Object write to a size-limited directory: the compiler reports a driver
    // error (not a signal), leaves the old output untouched and cleans its
    // scratch directory. The file-size limit applies to every file the
    // compiler writes, including the temporary object and its directory.
    let output = run_limited(
        &["build", &hello, "-o", "prog"],
        fs::File::create(dir.join("b.out")).expect("create"),
        None,
    );
    assert_eq!(
        output.status.code(),
        Some(1),
        "a limited object write must be a driver error with status 1, not a signal: {:?}, stderr {:?}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fs::read(dir.join("prog")).expect("read sentinel output"),
        b"old\n",
        "a failed build changed the old output"
    );
    let mut entries = dir.entries();
    entries.retain(|name| !name.ends_with(".out") && !name.ends_with(".err"));
    assert_eq!(
        entries,
        vec!["hello.rf", "prog"],
        "scratch files were left behind"
    );
}

// REQ-087: artifacts, permissions, and cleanup.

#[test]
fn req_087_artifacts_and_permissions() {
    require_linux!();
    let dir = TempDir::new("cli-artifacts");
    let input = copy_fixture(&dir, "hello.rf");

    let run = build(&dir, &input, "prog");
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(run.err(), "");
    assert_eq!(dir.entries(), vec!["hello.rf", "prog"]);
    assert_prints_hello(&dir, "prog");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::metadata(dir.join("prog")).expect("metadata for built program");
        let mode = metadata.permissions().mode();
        assert!(mode & 0o111 != 0, "no executable bit is set: mode {mode:o}");
        assert!(
            mode & 0o100 != 0,
            "owner execute bit is not set: mode {mode:o}"
        );
    }

    // The object file is removed from the directory holding the output.
    let out_dir = dir.join("out");
    fs::create_dir(&out_dir).expect("create output directory");
    let nested = build(&dir, &input, "out/prog");
    assert_eq!(nested.status, 0, "stderr: {}", nested.err());
    assert_prints_hello(&dir, "out/prog");
    assert_eq!(names(&out_dir), vec!["prog"]);
    assert_eq!(dir.entries(), vec!["hello.rf", "out", "prog"]);

    // A failed compile leaves no artifact at all.
    let bad = copy_fixture(&dir, "err_type_mismatch.rf");
    let failed = build(&dir, &bad, "badprog");
    assert_eq!(failed.status, 1);
    assert!(!dir.join("badprog").exists());
    assert_eq!(
        dir.entries(),
        vec!["err_type_mismatch.rf", "hello.rf", "out", "prog"]
    );

    // A failed link removes its temporary object and writes no output.
    let clean = TempDir::new("cli-artifacts-link");
    let hello = copy_fixture(&clean, "hello.rf");
    let empty_bin = TempDir::new("cli-artifacts-empty-bin");
    let path = empty_bin.path().to_str().expect("PATH is UTF-8");
    let failed = reef_env(&clean, &["build", &hello, "-o", "prog"], &[("PATH", path)]);
    assert_eq!(failed.status, 1);
    assert_eq!(failed.out(), "");
    assert_eq!(clean.entries(), vec!["hello.rf"]);
    assert!(!clean.join("prog").exists());

    // Default output `a.out` is an executable in the current directory too.
    let default = TempDir::new("cli-artifacts-default");
    let hello = copy_fixture(&default, "hello.rf");
    let built = reef(&default, &["build", &hello]);
    assert_eq!(built.status, 0, "stderr: {}", built.err());
    assert_eq!(built.out(), "");
    assert_eq!(built.err(), "");
    assert_eq!(default.entries(), vec!["a.out", "hello.rf"]);
    assert_prints_hello(&default, "a.out");
}

// REQ-089: M1 accepts no options beyond the documented ones.

#[test]
fn req_089_no_extra_options() {
    let dir = TempDir::new("cli-extra-options");
    let source = write_source(&dir, "hello.rf", "fn main() {\n    print(\"hello\");\n}\n");
    let before = dir.entries();

    let rejected = [
        "--release",
        "-O2",
        "-O",
        "--emit=obj",
        "--emit",
        "--target=x86_64-unknown-linux-gnu",
        "--target",
        "-v",
        "--verbose",
        "--debug",
        "--opt-level=0",
        "--out-dir",
        "--color=never",
        "--json",
        "-g",
    ];
    for option in rejected {
        assert_usage_error(
            &dir,
            &["build", &source, option],
            &format!("unknown option `{option}`"),
            BUILD_USAGE,
        );
        assert_usage_error(
            &dir,
            &["build", option, &source],
            &format!("unknown option `{option}`"),
            BUILD_USAGE,
        );
    }
    assert_eq!(dir.entries(), before, "a rejected option created a file");

    // There is no `reef run` subcommand, nor any other subcommand.
    assert_usage_error(
        &dir,
        &["run", &source],
        "unknown subcommand `run`",
        TOP_USAGE,
    );
    assert_usage_error(
        &dir,
        &["check", &source],
        "unknown subcommand `check`",
        TOP_USAGE,
    );
    assert_usage_error(
        &dir,
        &["fmt", "--check"],
        "unknown subcommand `fmt`",
        TOP_USAGE,
    );

    // Environment variables do not change compilation: the documented
    // options, the source, and the toolchain on PATH are all a build reads.
    if supported() {
        let env_dir = TempDir::new("cli-extra-options-env");
        let input = copy_fixture(&env_dir, "hello.rf");
        let run = reef_env(
            &env_dir,
            &["build", &input, "-o", "prog"],
            &[
                ("CC", "/nonexistent/reef-test-cc"),
                ("REEF_OPT_LEVEL", "2"),
                ("REEF_TARGET", "bogus-target"),
                ("REEF_OUTPUT", "elsewhere"),
                ("REEF_ERROR_FORMAT", "json"),
                ("REEF_EDITION", "m2"),
                ("RUSTFLAGS", "--reef-test-flag"),
            ],
        );
        assert_eq!(run.status, 0, "stderr: {}", run.err());
        assert_eq!(run.out(), "");
        assert_eq!(run.err(), "");
        assert_prints_hello(&env_dir, "prog");
        assert_eq!(env_dir.entries(), vec!["hello.rf", "prog"]);
    }
}

// REQ-076 and REQ-063: a successful build is silent.

#[test]
fn req_076_success_is_silent() {
    require_linux!();
    let dir = TempDir::new("cli-silent");
    let input = copy_fixture(&dir, "hello.rf");

    let plain = build(&dir, &input, "plain");
    assert_eq!(plain.status, 0, "stderr: {}", plain.err());
    assert_eq!(plain.out(), "");
    assert_eq!(plain.err(), "");

    // `--error-format=json` changes nothing on success.
    let json = reef(
        &dir,
        &["build", "--error-format=json", &input, "-o", "jsonprog"],
    );
    assert_eq!(json.status, 0, "stderr: {}", json.err());
    assert_eq!(json.out(), "");
    assert_eq!(json.err(), "");

    // Nor does writing to the default output path.
    let default = reef(&dir, &["build", &input]);
    assert_eq!(default.status, 0, "stderr: {}", default.err());
    assert_eq!(default.out(), "");
    assert_eq!(default.err(), "");
    assert!(dir.join("a.out").is_file());

    // The program itself writes only what its `print` statements produce.
    let ran = run_program(&dir.join("plain"));
    assert_eq!(ran.status, 0);
    assert_eq!(ran.out(), "hello\n");
    assert_eq!(ran.err(), "");

    assert_eq!(
        dir.entries(),
        vec!["a.out", "hello.rf", "jsonprog", "plain"]
    );
}

// REQ-077 (and REQ-078): driver errors are single `error:` lines, exit 1,
// and are not affected by `--error-format`.

#[test]
fn req_077_driver_errors() {
    let dir = TempDir::new("cli-driver-errors");

    // A missing input file.
    let missing = reef(&dir, &["build", "missing.rf"]);
    assert_driver_error(&missing, "cannot read `missing.rf`");
    assert_eq!(dir.entries(), Vec::<String>::new());

    // `--error-format=json` does not change driver errors.
    let missing_json = reef(&dir, &["build", "missing.rf", "--error-format=json"]);
    assert_driver_error(&missing_json, "cannot read `missing.rf`");
    assert!(
        !missing_json.err().starts_with('{'),
        "driver error was formatted as JSON"
    );

    // An unreadable input: a directory is not a source file.
    let directory = reef(&dir, &["build", "."]);
    assert_driver_error(&directory, "cannot read `.`");

    if supported() {
        let hello = copy_fixture(&dir, "hello.rf");

        // An output path whose directory does not exist cannot be written.
        let unwritable = reef(&dir, &["build", &hello, "-o", "missing-dir/prog"]);
        assert_driver_error(&unwritable, "cannot write temporary object file");
        assert!(!dir.join("missing-dir").exists());

        // A link failure: no `cc` on PATH.
        let empty_bin = TempDir::new("cli-driver-errors-empty-bin");
        let path = empty_bin.path().to_str().expect("PATH is UTF-8");
        let link_failure = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", path)]);
        assert_driver_error(&link_failure, "failed to run the system linker driver `cc`");
        assert_eq!(dir.entries(), vec!["hello.rf"]);

        // The same with JSON selected: still one text line.
        let link_failure_json = reef_env(
            &dir,
            &["build", "--error-format=json", &hello, "-o", "prog"],
            &[("PATH", path)],
        );
        assert_driver_error(
            &link_failure_json,
            "failed to run the system linker driver `cc`",
        );
        assert_eq!(dir.entries(), vec!["hello.rf"]);

        // The same input builds once a linker is available again.
        let built = build(&dir, &hello, "prog");
        assert_eq!(built.status, 0, "stderr: {}", built.err());
        assert_prints_hello(&dir, "prog");
    } else {
        // An unsupported host is reported as a driver error, not a panic or a
        // source diagnostic.
        let hello = copy_fixture(&dir, "hello.rf");
        let run = build(&dir, &hello, "prog");
        assert_eq!(run.status, 1);
        assert_eq!(run.out(), "");
        assert_eq!(
            run.err(),
            "error: unsupported host: Reef targets Linux x86-64 only\n"
        );
        assert!(!dir.join("prog").exists());

        let run_json = reef(
            &dir,
            &["build", "--error-format=json", &hello, "-o", "prog"],
        );
        assert_eq!(
            run_json.err(),
            "error: unsupported host: Reef targets Linux x86-64 only\n"
        );
        assert_eq!(dir.entries(), vec!["hello.rf"]);
    }
}

// REQ-077: a linker that starts, writes a partial output and exits non-zero
// is a link failure too: its message is one driver-error line, the previous
// output is untouched, and no temporary files remain.

#[cfg(unix)]
#[test]
fn linker_that_writes_and_fails_is_a_clean_link_failure() {
    require_linux!();
    let dir = TempDir::new("cli-linker-partial");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");

    // A `cc` stand-in in a subdirectory of the working directory, reached by
    // a relative PATH entry so a TMPDIR containing a colon cannot split it.
    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    write_executable_script(
        &cc,
        "#!/bin/sh\nprintf 'partial' > \"$2\"\nprintf 'first line\\nsecond line\\n' >&2\nexit 1\n",
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("error: linker failed: first line; second line\n"),
        "linker message was not collapsed: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read previous output"),
        b"old contents",
        "a failed link changed the old output"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert_eq!(names(&bin), vec!["cc"]);
}

// REQ-084, REQ-087: a linker that exits 0 but produces an empty file (or a
// file that is not a Linux x86-64 ELF executable) is a link failure: it must
// not replace the previous output, which stays byte for byte, and no
// temporary file may remain.

#[cfg(unix)]
#[test]
fn linker_that_succeeds_with_an_empty_file_is_a_clean_link_failure() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-empty-ok");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // $2 is the output path: create an empty file and report success.
    write_executable_script(&cc, "#!/bin/sh\n: > \"$2\"\nexit 0\n");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err().starts_with(
            "error: linker failed: the linker reported success but produced an empty file"
        ),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read previous output"),
        b"old contents",
        "an empty linked output replaced the old one"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert_eq!(names(&bin), vec!["cc"]);

    // A non-empty file that is not an ELF executable is refused too.
    let text_cc = bin.join("cc");
    write_executable_script(
        &text_cc,
        "#!/bin/sh\nprintf 'not an elf' > \"$2\"\nexit 0\n",
    );
    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("error: linker failed: the linker output is not an ELF file"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read previous output"),
        b"old contents",
        "a non-ELF linked output replaced the old one"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);

    // An ELF prefix that is only 20 bytes (the old 20-byte check accepted
    // it), a 63-byte truncated header, and a complete, structurally valid
    // ET_REL relocatable object are refused: the previous output keeps its
    // bytes and permissions, and the build reports one driver-error line.
    let mut header20 = vec![0u8; 20];
    header20[0..4].copy_from_slice(b"\x7fELF");
    header20[4] = 2;
    header20[5] = 1;
    header20[6] = 1;
    header20[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    header20[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    fs::write(bin.join("sample.elf"), &header20).expect("write 20-byte header sample");

    let mut header63 = header20.clone();
    header63.resize(63, 0);
    fs::write(bin.join("sample63.elf"), &header63).expect("write 63-byte header sample");

    // A complete 64-byte Elf64_Ehdr plus one PT_LOAD program header, with
    // e_type ET_REL (1): a relocatable object rather than an executable.
    let mut relocatable = vec![0u8; 128];
    relocatable[0..4].copy_from_slice(b"\x7fELF");
    relocatable[4] = 2;
    relocatable[5] = 1;
    relocatable[6] = 1;
    relocatable[16..18].copy_from_slice(&1u16.to_le_bytes()); // ET_REL
    relocatable[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    relocatable[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
    relocatable[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    relocatable[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
    relocatable[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    relocatable[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
    relocatable[64..68].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    relocatable[72..80].copy_from_slice(&0u64.to_le_bytes());
    relocatable[96..104].copy_from_slice(&128u64.to_le_bytes()); // p_filesz
    relocatable[104..112].copy_from_slice(&128u64.to_le_bytes()); // p_memsz
    fs::write(bin.join("rel.o"), &relocatable).expect("write ET_REL sample");

    // A structurally valid ET_DYN executable with a valid PT_LOAD and a
    // PT_INTERP path that starts near the end and runs past it.
    // File length 192: the two-entry program header table ends at 176, and
    // the interpreter segment at offset 180 with 32 bytes ends at 212.
    let mut interp_sample = vec![0u8; 192];
    interp_sample[0..4].copy_from_slice(b"\x7fELF");
    interp_sample[4] = 2;
    interp_sample[5] = 1;
    interp_sample[6] = 1;
    interp_sample[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
    interp_sample[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    interp_sample[20..24].copy_from_slice(&1u32.to_le_bytes()); // e_version
    interp_sample[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    interp_sample[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
    interp_sample[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    interp_sample[56..58].copy_from_slice(&2u16.to_le_bytes()); // e_phnum
    // First PT_LOAD inside the file: p_offset 0, p_filesz/memsz 128.
    interp_sample[64..68].copy_from_slice(&1u32.to_le_bytes());
    interp_sample[96..104].copy_from_slice(&128u64.to_le_bytes());
    interp_sample[104..112].copy_from_slice(&128u64.to_le_bytes());
    // Second entry, PT_INTERP (3), path starts at 180 with 32 bytes: past 192.
    let second = 64 + 56;
    interp_sample[second..second + 4].copy_from_slice(&3u32.to_le_bytes());
    interp_sample[second + 8..second + 16].copy_from_slice(&180u64.to_le_bytes());
    interp_sample[second + 32..second + 40].copy_from_slice(&32u64.to_le_bytes());
    interp_sample[second + 40..second + 48].copy_from_slice(&32u64.to_le_bytes());
    fs::write(bin.join("interp.elf"), &interp_sample).expect("write PT_INTERP sample");

    let permissions_before = fs::metadata(&previous)
        .expect("metadata before")
        .permissions();
    // A structurally valid ET_DYN with a valid PT_LOAD and an empty PT_INTERP
    // (p_filesz 0): no loader path, refused by its own rule.
    let mut empty_interp = vec![0u8; 192];
    empty_interp[0..4].copy_from_slice(b"\x7fELF");
    empty_interp[4] = 2;
    empty_interp[5] = 1;
    empty_interp[6] = 1;
    empty_interp[16..18].copy_from_slice(&3u16.to_le_bytes());
    empty_interp[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    empty_interp[20..24].copy_from_slice(&1u32.to_le_bytes());
    empty_interp[32..40].copy_from_slice(&64u64.to_le_bytes());
    empty_interp[52..54].copy_from_slice(&64u16.to_le_bytes());
    empty_interp[54..56].copy_from_slice(&56u16.to_le_bytes());
    empty_interp[56..58].copy_from_slice(&2u16.to_le_bytes());
    empty_interp[64..68].copy_from_slice(&1u32.to_le_bytes());
    empty_interp[96..104].copy_from_slice(&128u64.to_le_bytes());
    empty_interp[104..112].copy_from_slice(&128u64.to_le_bytes());
    let second = 64 + 56;
    empty_interp[second..second + 4].copy_from_slice(&3u32.to_le_bytes());
    empty_interp[second + 8..second + 16].copy_from_slice(&128u64.to_le_bytes());
    fs::write(bin.join("emptyinterp.elf"), &empty_interp).expect("write empty PT_INTERP sample");

    for (sample, expected_fragment) in [
        ("sample.elf", "cannot read the linked output header"),
        ("sample63.elf", "cannot read the linked output header"),
        ("rel.o", "not an executable ELF file"),
        ("interp.elf", "outside the file"),
        ("emptyinterp.elf", "empty interpreter"),
    ] {
        write_executable_script(
            &text_cc,
            format!("#!/bin/sh\ncp ./bin/{sample} \"$2\"\nexit 0\n"),
        );
        let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
        assert_eq!(run.status, 1, "{sample}: stderr: {}", run.err());
        assert_eq!(run.out(), "", "{sample}");
        assert!(
            run.err().contains(expected_fragment),
            "{sample}: unexpected message: {:?}",
            run.err()
        );
        assert_eq!(run.err().lines().count(), 1, "{sample}: {}", run.err());
        assert_eq!(
            fs::read(&previous).expect("read previous output"),
            b"old contents",
            "{sample}: the invalid output replaced the old one"
        );
        assert_eq!(
            fs::metadata(&previous)
                .expect("metadata after")
                .permissions()
                .mode(),
            permissions_before.mode(),
            "{sample}: the old output permissions changed"
        );
        assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"], "{sample}");
    }
}

// REQ-087: removing the intermediate object file happens before the output
// is committed. If the removal fails, the build fails with a driver error
// and the previous output keeps its bytes and permissions; a linker that
// creates a valid executable and then removes its own object file (or a
// second process removes it) triggers exactly that path.

#[cfg(unix)]
#[test]
fn failed_object_removal_keeps_the_previous_output() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-rm-obj");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o750)).expect("set old mode");

    // Find the real system cc, so the stand-in can produce a genuine
    // executable before deleting the temporary object file.
    let real_cc = Command::new("sh")
        .arg("-c")
        .arg("command -v cc")
        .output()
        .expect("locate cc");
    let real_cc = String::from_utf8_lossy(&real_cc.stdout).trim().to_string();
    assert!(!real_cc.is_empty(), "no system cc found");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // $1 = -o, $2 = partial output, $3 = object file. Link with the system
    // cc, then remove $3 before exiting 0 so the compiler's own explicit
    // removal fails.
    write_executable_script(
        &cc,
        format!("#!/bin/sh\n\"{real_cc}\" \"$@\" || exit 1\nrm -f \"$3\"\nexit 0\n"),
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("error: cannot remove temporary object file: "),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read previous output"),
        b"old contents",
        "a failed object cleanup replaced the old output"
    );
    assert_eq!(
        fs::metadata(&previous)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777,
        0o750,
        "a failed object cleanup changed the old output permissions"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert_eq!(names(&bin), vec!["cc"]);
}

// REQ-087: a linker that reports success but leaves extra entries in the
// scratch directory must not leave them behind after a successful build: a
// plain extra file and a nested directory without owner write permission are
// removed before the output is committed.
#[cfg(unix)]
#[test]
fn linker_success_cleans_scratch_leftovers() {
    require_linux!();
    let dir = TempDir::new("cli-linker-leftovers");
    let hello = copy_fixture(&dir, "hello.rf");
    let real_cc = Command::new("sh")
        .arg("-c")
        .arg("command -v cc")
        .output()
        .expect("locate cc");
    let real_cc = String::from_utf8_lossy(&real_cc.stdout).trim().to_string();
    assert!(!real_cc.is_empty(), "no system cc found");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // Link for real, then leave an extra file and a 0500 nested directory
    // holding a file in the scratch directory (the parent of $2).
    write_executable_script(
        &cc,
        format!(
            "#!/bin/sh\n\"{real_cc}\" \"$@\" || exit 1\nprintf 'x' > \"$(dirname \"$2\")/leftover\"\nmkdir \"$(dirname \"$2\")/inner\"\nprintf 'y' > \"$(dirname \"$2\")/inner/kept\"\nchmod 0500 \"$(dirname \"$2\")/inner\"\nexit 0\n"
        ),
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert!(dir.join("prog").exists(), "the output must be in place");
}

// REQ-081, REQ-087: a linker that reports success after making its scratch
// directory un-writable must fail before the commit step, because the
// intermediate object file cannot be removed: the previous output keeps its
// bytes, and the failed cleanup is undone so nothing remains. On a host that can remove inside a
// 0500 directory (root keeps
// CAP_DAC_OVERRIDE) the probe is skipped.
#[cfg(unix)]
#[test]
fn linker_read_only_scratch_keeps_the_previous_output() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    // Probe first: this test only means something when the process really
    // cannot remove a file inside a 0500 directory it owns.
    {
        let probe = TempDir::new("cli-probe-ro");
        let inner = probe.join("ro");
        fs::create_dir(&inner).expect("create probe");
        let file = inner.join("f");
        fs::write(&file, b"x").expect("write probe file");
        fs::set_permissions(&inner, fs::Permissions::from_mode(0o500)).expect("chmod probe");
        if fs::remove_file(&file).is_ok() {
            return; // removal cannot be blocked here; nothing to assert
        }
        let _ = fs::set_permissions(&inner, fs::Permissions::from_mode(0o700));
    }

    let dir = TempDir::new("cli-linker-ro-scratch");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    // Distinctive previous contents and mode, so an identical rebuilt program
    // replacing this file cannot pass as "untouched".
    fs::write(&previous, b"previous output bytes").expect("write old output");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o750)).expect("set old mode");
    let previous_identity = {
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::metadata(&previous).expect("old output metadata");
        (metadata.dev(), metadata.ino(), metadata.mode() & 0o777)
    };
    let real_cc = Command::new("sh")
        .arg("-c")
        .arg("command -v cc")
        .output()
        .expect("locate cc");
    let real_cc = String::from_utf8_lossy(&real_cc.stdout).trim().to_string();
    assert!(!real_cc.is_empty(), "no system cc found");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // Link for real, then make the scratch directory un-writable while
    // reporting success: the commit steps below cannot remove the object.
    write_executable_script(
        &cc,
        format!(
            "#!/bin/sh\n\"{real_cc}\" \"$@\" || exit 1\nchmod 0500 \"$(dirname \"$2\")\"\nexit 0\n"
        ),
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(
        run.err()
            .starts_with("error: cannot remove temporary object file:")
            && run.err().lines().count() == 1,
        "unexpected error: {:?}",
        run.err()
    );
    assert_eq!(
        fs::read(&previous).expect("read previous output"),
        b"previous output bytes",
        "a cleanup failure before the commit changed the old output"
    );
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = fs::metadata(&previous).expect("old output metadata");
        assert_eq!(
            (metadata.dev(), metadata.ino(), metadata.mode() & 0o777),
            previous_identity,
            "a cleanup failure before the commit replaced or rechmodded the old output"
        );
    }
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert_eq!(names(&bin), vec!["cc"]);
}

// REQ-070, REQ-081, REQ-087: a linker that exits 0 after hard-linking the old
// output to the partial output path must be refused before any permission
// change, because chmod on the shared inode would alter the old output's
// mode even though the build fails.

#[cfg(unix)]
#[test]
fn linker_output_hard_link_to_old_output_keeps_old_mode() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-alias");
    let hello = copy_fixture(&dir, "hello.rf");
    let built = build(&dir, &hello, "prog");
    assert_eq!(built.status, 0, "stderr: {}", built.err());
    let previous = dir.join("prog");
    let old_bytes = fs::read(&previous).expect("read old prog");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o640)).expect("set old mode 0640");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // $2 is the partial output inside the scratch directory: hard-link the
    // old output there and report success, so the partial output aliases it.
    write_executable_script(&cc, "#!/bin/sh\nln ./prog \"$2\" || exit 1\nexit 0\n");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("error: linker failed: the output file aliases the previous output file"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read old prog"),
        old_bytes,
        "the aliased build changed the old output bytes"
    );
    assert_eq!(
        fs::metadata(&previous)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777,
        0o640,
        "the aliased build changed the old output mode"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
    assert_eq!(names(&bin), vec!["cc"]);
}

// REQ-070, REQ-081, REQ-087: a cc wrapper that hard-links the old output to
// the partial path must be refused before anything adds a permission bit to
// it, including the owner-read bit check_linked adds to a 0200 file
// The old output keeps its 0200 mode (asserted from metadata,
// before restoring readability to compare bytes).

#[cfg(unix)]
#[test]
fn linker_alias_with_unreadable_old_output_keeps_mode_before_chmod() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-alias-0200");
    let hello = copy_fixture(&dir, "hello.rf");
    let built = build(&dir, &hello, "prog");
    assert_eq!(built.status, 0, "stderr: {}", built.err());
    let previous = dir.join("prog");
    let old_bytes = fs::read(&previous).expect("read old prog");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o200)).expect("set old mode 0200");
    // A process with CAP_DAC_OVERRIDE (root in a container) can still open a
    // 0200 file for reading; the mode check below is valid either way, but
    // the read-bit restore path only runs for an unprivileged process.
    let readable_directly = fs::File::open(&previous).is_ok();

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    write_executable_script(&cc, "#!/bin/sh\nln ./prog \"$2\" || exit 1\nexit 0\n");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err()
            .starts_with("error: linker failed: the output file aliases"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    let mode = fs::metadata(&previous)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o200,
        "the aliased build added a permission bit to the old output (readable directly: {readable_directly})"
    );
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o600)).expect("restore read");
    assert_eq!(
        fs::read(&previous).expect("read old prog"),
        old_bytes,
        "the aliased build changed the old output bytes"
    );
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "prog"]);
}

// REQ-070, REQ-081, REQ-087: a hard-linked partial output that is not the old
// output (another file with a second name) is refused before the chmod,
// because changing its mode would change the other name's mode too. The
// non-linked control builds normally.

#[cfg(unix)]
#[test]
fn linker_output_with_multiple_hard_links_is_refused() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-nlink");
    let hello = copy_fixture(&dir, "hello.rf");
    let other = dir.join("other");
    // The stand-in links the partial output to another path in the workdir,
    // so the partial output has two names; it exits 0 with a valid ELF.
    let valid = {
        // Build the valid ELF first in a sub-directory and copy it as the
        // linked result.
        let sub = TempDir::new("cli-linker-nlink-src");
        let in_sub = copy_fixture(&sub, "hello.rf");
        let built = build(&sub, &in_sub, "valid");
        assert_eq!(built.status, 0, "stderr: {}", built.err());
        fs::read(sub.join("valid")).expect("read valid elf")
    };
    fs::write(&other, &valid).expect("write other");
    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    write_executable_script(&cc, "#!/bin/sh\nln ./other \"$2\" || exit 1\nexit 0\n");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());
    let other_mode_before = fs::metadata(&other).expect("metadata").permissions().mode() & 0o777;

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(
        run.err().starts_with("error: linker failed:"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::metadata(&other).expect("metadata").permissions().mode() & 0o777,
        other_mode_before,
        "a hard-linked partial output changed the other link's mode"
    );
    assert!(!dir.join("prog").exists(), "a refused link wrote prog");
    assert_eq!(dir.entries(), vec!["bin", "hello.rf", "other"]);
}

// REQ-090: a linker failure detail that quotes the output path must escape
// that path: an output directory whose name has a line feed must not turn
// the driver error into several lines.

#[cfg(unix)]
#[test]
fn linker_failure_detail_escapes_paths() {
    require_linux!();
    let dir = TempDir::new("cli-linker-escape");
    let out_dir = dir.join("line\nbreak");
    fs::create_dir(&out_dir).expect("create output directory");
    fs::copy(fixtures().join("hello.rf"), out_dir.join("hello.rf")).expect("copy hello");
    let hello = "line\nbreak/hello.rf";

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    write_executable_script(
        &cc,
        "#!/bin/sh\nprintf 'cannot open %s\n' \"$2\" >&2\nexit 1\n",
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(
        &dir,
        &["build", hello, "-o", "line\nbreak/prog"],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(
        run.err().lines().count(),
        1,
        "escaped detail must stay one line: {:?}",
        run.err()
    );
    assert!(
        run.err().contains("\\nbreak"),
        "the path in the linker detail was not escaped: {:?}",
        run.err()
    );

    // A path that starts with a space must keep that space when a linker
    // quotes it at the start of its line (REQ-090 escapes only backslash, LF,
    // and CR). The leading whitespace of the path is preserved, not trimmed.
    let space_dir = dir.join(" dir");
    fs::create_dir(&space_dir).expect("create leading-space directory");
    fs::copy(fixtures().join("hello.rf"), space_dir.join("hello.rf")).expect("copy hello");
    let space_cc = bin.join("cc");
    write_executable_script(
        &space_cc,
        "#!/bin/sh\nprintf '%s: failed\\n' \"$2\" >&2\nexit 1\n",
    );
    let run = reef_env(
        &dir,
        &["build", " dir/hello.rf", "-o", " dir/prog"],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(run.err().lines().count(), 1, "{:?}", run.err());
    assert!(
        run.err().contains("error: linker failed:  dir/.reef-"),
        "the leading space of the quoted path was trimmed: {:?}",
        run.err()
    );
    assert!(
        run.err().contains("/output: failed"),
        "the quoted path was not shown: {:?}",
        run.err()
    );

    // A tab at the start of a path is preserved the same way.
    let tab_dir = dir.join("\tdir");
    fs::create_dir(&tab_dir).expect("create leading-tab directory");
    fs::copy(fixtures().join("hello.rf"), tab_dir.join("hello.rf")).expect("copy hello");
    let run = reef_env(
        &dir,
        &["build", "\tdir/hello.rf", "-o", "\tdir/prog"],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(run.err().lines().count(), 1, "{:?}", run.err());
    assert!(
        run.err().contains("error: linker failed: \tdir/.reef-"),
        "the leading tab of the quoted path was trimmed: {:?}",
        run.err()
    );

    // A tool that quotes only the scratch directory (not the full file path)
    // must still have the directory's LF/CR escaped, because the directory is
    // one of the paths handed to cc. Here the directory name
    // also carries a backslash and a carriage return.
    let odd_dir = "line\ncr\rback\\slash";
    fs::create_dir(dir.join(odd_dir)).expect("create odd directory");
    fs::copy(
        fixtures().join("hello.rf"),
        dir.join(odd_dir).join("hello.rf"),
    )
    .expect("copy hello");
    let dir_cc = bin.join("cc");
    write_executable_script(
        &dir_cc,
        "#!/bin/sh\ndir=\"${2%/*}\"\nprintf 'cannot open %s\\n' \"$dir\" >&2\nexit 1\n",
    );
    let hello_odd = format!("{odd_dir}/hello.rf");
    let out_odd = format!("{odd_dir}/prog");
    let run = reef_env(
        &dir,
        &["build", &hello_odd, "-o", &out_odd],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(
        run.err().lines().count(),
        1,
        "a directory-only detail must stay one line: {:?}",
        run.err()
    );
    assert!(
        run.err()
            .starts_with("error: linker failed: cannot open line\\ncr\\rback\\\\slash/.reef-"),
        "the scratch directory path was not escaped: {:?}",
        run.err()
    );
}

// REQ-090: a linker failure detail that quotes the output directory (the
// scratch directory's parent) or a directory whose name is a single backslash
// escapes each path exactly once.

#[cfg(unix)]
#[test]
fn linker_failure_detail_escapes_its_output_directory() {
    require_linux!();
    let dir = TempDir::new("cli-linker-escape-parent");
    let odd_dir = "line\ncr\rback\\slash";
    fs::create_dir(dir.join(odd_dir)).expect("create odd directory");
    fs::copy(
        fixtures().join("hello.rf"),
        dir.join(odd_dir).join("hello.rf"),
    )
    .expect("copy hello");
    let hello_odd = format!("{odd_dir}/hello.rf");
    let out_odd = format!("{odd_dir}/prog");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // Echo the output directory: the parent of the scratch directory that
    // holds $2.
    write_executable_script(
        &cc,
        "#!/bin/sh\nparent=$(dirname \"$(dirname \"$2\")\")\nprintf 'cannot open %s\\n' \"$parent\" >&2\nexit 1\n",
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(
        &dir,
        &["build", &hello_odd, "-o", &out_odd],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(
        run.err().lines().count(),
        1,
        "a parent-directory detail must stay one line: {:?}",
        run.err()
    );
    assert!(
        run.err()
            .starts_with("error: linker failed: cannot open line\\ncr\\rback\\\\slash\n"),
        "the output directory path was not escaped: {:?}",
        run.err()
    );

    // A directory whose name is a single backslash: a tool echoing the
    // temporary output path must have that one backslash escaped exactly
    // once. Escaping the scratch directory after the partial path would
    // escape it a second time.
    let slash_dir = dir.join("\\");
    fs::create_dir(&slash_dir).expect("create backslash directory");
    fs::copy(fixtures().join("hello.rf"), slash_dir.join("hello.rf")).expect("copy hello");
    write_executable_script(
        &cc,
        "#!/bin/sh\nprintf 'cannot open %s\\n' \"$2\" >&2\nexit 1\n",
    );
    let run = reef_env(
        &dir,
        &["build", "\\/hello.rf", "-o", "\\/prog"],
        &[("PATH", &path)],
    );
    assert_eq!(run.status, 1, "stderr: {:?}", run.err());
    assert_eq!(run.err().lines().count(), 1, "{:?}", run.err());
    assert!(
        run.err()
            .starts_with("error: linker failed: cannot open \\\\/.reef-"),
        "the single backslash was not escaped exactly once: {:?}",
        run.err()
    );
    assert!(
        !run.err()
            .starts_with("error: linker failed: cannot open \\\\\\\\"),
        "the single backslash was escaped more than once: {:?}",
        run.err()
    );
}

// REQ-087: a linker that leaves a partial output and takes the write
// permission away from the scratch directory still exits with a clean link
// failure: the compiler restores its own directory's owner bits, removes the
// temporary files, and leaves the old output untouched.

#[cfg(unix)]
#[test]
fn linker_failure_restores_scratch_permissions_and_cleans_up() {
    require_linux!();
    let dir = TempDir::new("cli-linker-cleanup-mode");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // Write a partial output, make the scratch directory (the parent of $2)
    // read-only, and fail.
    write_executable_script(
        &cc,
        "#!/bin/sh\nprintf 'partial' > \"$2\"\nchmod 0500 \"$(dirname \"$2\")\"\nprintf 'cannot link\\n' >&2\nexit 1\n",
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err().starts_with("error: linker failed: cannot link\n"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read old output"),
        b"old contents",
        "a failed link changed the old output"
    );
    assert_eq!(
        dir.entries(),
        vec!["bin", "hello.rf", "prog"],
        "a read-only scratch directory was left behind"
    );
}

// a failed linker that leaves a nested directory inside the
// scratch directory at mode 0500 holding a file must still leave nothing
// behind: the failure cleanup restores the owner access bits of the whole
// tree before removing it.
#[cfg(unix)]
#[test]
fn linker_failure_removes_a_restricted_nested_directory() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-cleanup-nested");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    // Leave a nested directory at 0500 inside the scratch directory ($2's
    // parent) holding a file, then fail.
    write_executable_script(
        &cc,
        "#!/bin/sh\nprintf 'partial' > \"$2\"\nmkdir \"$(dirname \"$2\")/inner\"\nprintf 'y' > \"$(dirname \"$2\")/inner/kept\"\nchmod 0500 \"$(dirname \"$2\")/inner\"\nprintf 'cannot link\\n' >&2\nexit 1\n",
    );
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(
        run.err().starts_with("error: linker failed: cannot link\n"),
        "unexpected message: {:?}",
        run.err()
    );
    assert_eq!(run.err().lines().count(), 1, "{}", run.err());
    assert_eq!(
        fs::read(&previous).expect("read old output"),
        b"old contents",
        "a failed link changed the old output"
    );
    // Clean the nested directory if this host could not remove it, only so
    // the assertion below reports the build's leftover rather than failing
    // the temporary-directory teardown.
    for entry in fs::read_dir(dir.path()).expect("read temp dir").flatten() {
        let path = entry.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(".reef-"))
        {
            let inner = path.join("inner");
            let _ = fs::set_permissions(&inner, fs::Permissions::from_mode(0o700));
            let _ = fs::remove_dir_all(&path);
        }
    }
    let mut entries: Vec<String> = fs::read_dir(dir.path())
        .expect("read temp dir")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    entries.sort();
    assert_eq!(
        entries,
        vec!["bin", "hello.rf", "prog"],
        "a nested 0500 directory blocked the failure cleanup"
    );
}

// REQ-084, REQ-087: a linker that exits 0 after leaving a symbolic link, a
// dangling symbolic link, or a directory at the temporary output path is a
// clean link failure: the old output and the link target keep their bytes
// and permissions, and the scratch directory is removed.

#[cfg(unix)]
#[test]
fn linker_symlink_and_directory_products_are_refused_and_cleaned_up() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-products");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o640)).expect("set old mode");

    // A valid executable in the work directory: a stand-in can link the
    // temporary output to it. A build of the fixture produces the real bytes.
    let valid_dir = TempDir::new("cli-linker-products-valid");
    let valid_in = copy_fixture(&valid_dir, "hello.rf");
    let built = build(&valid_dir, &valid_in, "valid");
    assert_eq!(built.status, 0, "stderr: {}", built.err());
    let target = dir.join("target.elf");
    fs::copy(valid_dir.join("valid"), &target).expect("copy valid ELF");
    fs::set_permissions(&target, fs::Permissions::from_mode(0o640)).expect("set target mode");
    let target_bytes = fs::read(&target).expect("read target");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    for (name, script) in [
        (
            "symlink",
            "#!/bin/sh\nln -s ../target.elf \"$2\" || exit 1\nexit 0\n",
        ),
        (
            "dangling",
            "#!/bin/sh\nln -s ../missing.elf \"$2\" || exit 1\nexit 0\n",
        ),
        ("directory", "#!/bin/sh\nmkdir \"$2\" || exit 1\nexit 0\n"),
    ] {
        write_executable_script(&cc, script);
        let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
        assert_eq!(run.status, 1, "{name}: stderr: {}", run.err());
        assert_eq!(run.out(), "", "{name}");
        assert!(
            run.err()
                .starts_with("error: linker failed: the linker reported success but the output is not a regular file"),
            "{name}: unexpected message: {:?}",
            run.err()
        );
        assert_eq!(run.err().lines().count(), 1, "{name}: {}", run.err());
        assert_eq!(
            fs::read(&previous).expect("read old output"),
            b"old contents",
            "{name}: the invalid output replaced the old one"
        );
        assert_eq!(
            fs::metadata(&previous)
                .expect("history")
                .permissions()
                .mode()
                & 0o777,
            0o640,
            "{name}: the old output mode changed"
        );
        assert_eq!(
            fs::read(&target).expect("read target"),
            target_bytes,
            "{name}: the link target bytes changed"
        );
        assert_eq!(
            fs::metadata(&target)
                .expect("target metadata")
                .permissions()
                .mode()
                & 0o777,
            0o640,
            "{name}: the link target mode changed"
        );
        assert_eq!(
            dir.entries(),
            vec!["bin", "hello.rf", "prog", "target.elf"],
            "{name}: the scratch directory was left behind"
        );
    }
}

// REQ-084, REQ-087: ELF products the kernel would reject are refused even
// when the remaining structure is valid: a PT_INTERP segment whose last byte
// is not NUL, one longer than 4096 bytes, and a program header table longer
// than 65536 bytes. The old output keeps its bytes and
// permissions and the scratch directory is removed.

#[cfg(unix)]
#[test]
fn linker_refuses_elf_products_the_kernel_would_reject() {
    use std::os::unix::fs::PermissionsExt;

    require_linux!();
    let dir = TempDir::new("cli-linker-elf-limits");
    let hello = copy_fixture(&dir, "hello.rf");
    let previous = dir.join("prog");
    fs::write(&previous, b"old contents").expect("write old output");
    fs::set_permissions(&previous, fs::Permissions::from_mode(0o640)).expect("set old mode");

    let bin = dir.join("bin");
    fs::create_dir(&bin).expect("create bin directory");
    let cc = bin.join("cc");
    let path = format!("./bin:{}", std::env::var("PATH").unwrap_or_default());

    // A minimal valid header: 64-byte Ehdr, a PT_LOAD covering the whole file
    // at vaddr 0x400000, the entry inside it, and `entries` program headers
    // starting at offset 64.
    let build = |entries: usize, total: usize| {
        let mut elf = vec![0u8; total];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[6] = 1;
        elf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        elf[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes()); // e_entry
        elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        elf[52..54].copy_from_slice(&64u16.to_le_bytes()); // e_ehsize
        elf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
        elf[56..58].copy_from_slice(&(entries as u16).to_le_bytes());
        let ph = 64;
        elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
        elf[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes()); // R|X
        elf[ph + 16..ph + 24].copy_from_slice(&0x40_0000u64.to_le_bytes());
        elf[ph + 32..ph + 40].copy_from_slice(&(total as u64).to_le_bytes());
        elf[ph + 40..ph + 48].copy_from_slice(&(total as u64).to_le_bytes());
        elf
    };
    let with_interp = |bytes: &[u8]| {
        let total = 200 + bytes.len();
        let mut elf = build(2, total);
        let second = 64 + 56;
        elf[second..second + 4].copy_from_slice(&3u32.to_le_bytes()); // PT_INTERP
        elf[second + 8..second + 16].copy_from_slice(&200u64.to_le_bytes());
        elf[second + 32..second + 40].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        elf[second + 40..second + 48].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        elf[200..200 + bytes.len()].copy_from_slice(bytes);
        elf
    };

    let trailing = with_interp(b"/lib/ld.so\x00X");
    fs::write(bin.join("interp-trailing.elf"), &trailing).expect("write trailing sample");

    let mut long_path = vec![b'/'; 4096];
    long_path.push(0);
    let oversized = with_interp(&long_path);
    fs::write(bin.join("interp-4097.elf"), &oversized).expect("write oversized interp sample");

    let big_table = build(1171, 64 + 1171 * 56);
    fs::write(bin.join("phdr-1171.elf"), &big_table).expect("write big table sample");

    for (sample, expected_fragment) in [
        ("interp-trailing.elf", "after its terminator"),
        ("interp-4097.elf", "invalid interpreter segment"),
        ("phdr-1171.elf", "too large"),
    ] {
        write_executable_script(
            &cc,
            format!("#!/bin/sh\ncp ./bin/{sample} \"$2\"\nexit 0\n"),
        );
        let run = reef_env(&dir, &["build", &hello, "-o", "prog"], &[("PATH", &path)]);
        assert_eq!(run.status, 1, "{sample}: stderr: {}", run.err());
        assert_eq!(run.out(), "", "{sample}");
        assert!(
            run.err().contains(expected_fragment),
            "{sample}: unexpected message: {:?}",
            run.err()
        );
        assert_eq!(run.err().lines().count(), 1, "{sample}: {}", run.err());
        assert_eq!(
            fs::read(&previous).expect("read old output"),
            b"old contents",
            "{sample}: the invalid output replaced the old one"
        );
        assert_eq!(
            fs::metadata(&previous)
                .expect("metadata after")
                .permissions()
                .mode()
                & 0o777,
            0o640,
            "{sample}: the old output mode changed"
        );
        assert_eq!(
            dir.entries(),
            vec!["bin", "hello.rf", "prog"],
            "{sample}: the scratch directory was left behind"
        );
    }
}

// REQ-087: a restrictive umask must not make the private scratch directory
// unusable. A umask of 0100 would strip the owner's search bit from a 0700
// mkdir request; the build must still succeed and leave a working program.

#[cfg(unix)]
#[test]
fn build_succeeds_under_a_restrictive_umask() {
    require_linux!();
    let dir = TempDir::new("cli-umask");
    let input = copy_fixture(&dir, "hello.rf");

    // 0100 strips the scratch directory's owner search bit; 0400 strips the
    // object file's owner read bit so cc could not reopen it.
    for mask in ["0100", "0400"] {
        let output_name = format!("prog-{mask}");
        let output = Command::new("sh")
            .arg("-c")
            .arg("umask $1; exec \"$2\" build \"$3\" -o \"$4\"")
            .arg("sh")
            .arg(mask)
            .arg(env!("CARGO_BIN_EXE_reef"))
            .arg(&input)
            .arg(&output_name)
            .current_dir(dir.path())
            .output()
            .expect("run reef under the umask");
        assert_eq!(
            output.status.code(),
            Some(0),
            "umask {mask}: stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout), "");
        assert!(output.stderr.is_empty());
        assert_prints_hello(&dir, &output_name);
    }
    let mut entries = dir.entries();
    entries.sort();
    assert_eq!(entries, vec!["hello.rf", "prog-0100", "prog-0400"]);
}

// REQ-081, REQ-087: the scratch directory never claims the output name, so
// an output named like a scratch candidate (`.reef-<pid>-0`) still builds.

#[cfg(unix)]
#[test]
fn output_named_like_a_scratch_directory_builds() {
    require_linux!();
    let dir = TempDir::new("cli-scratch-name");
    copy_fixture(&dir, "hello.rf");

    // After exec the child has the shell's pid, so the first scratch
    // candidate name equals the requested output name.
    let output = Command::new("sh")
        .arg("-c")
        .arg("exec \"$1\" build hello.rf -o \".reef-$$-0\"")
        .arg("sh")
        .arg(env!("CARGO_BIN_EXE_reef"))
        .current_dir(dir.path())
        .output()
        .expect("run reef with a scratch-like output name");
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "");
    assert!(output.stderr.is_empty());

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .expect("read dir")
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "extra files left: {names:?}");
    assert!(names.contains(&"hello.rf".to_string()), "{names:?}");
    let output_name = names
        .iter()
        .find(|name| name.starts_with(".reef-"))
        .expect("the output named like a scratch candidate is present")
        .clone();
    let built = run_program(&dir.join(&output_name));
    assert_eq!(built.status, 0);
    assert_eq!(built.out(), "hello\n");
}

// REQ-078: a deeply nested expression is handled without crashing the compiler.
//
// Parsing and type checking follow the expression tree recursively, so these
// programs need more stack than a default main thread provides. The driver
// runs the pipeline on a thread with a large stack, and a chain of prefix
// operators is parsed iteratively. Either way the build ends with a normal
// exit status and never with a stack overflow or panic output.

#[test]
fn internal_invariants_hold_for_unreachable_and_looping_code() {
    // REQ-078: no user program may reach an internal compiler panic. These
    // programs exercise the shapes that touch the compiler's own invariants:
    // single-assignment slots used after an early `return`, calls that appear
    // only in unreachable code, and slots read across a loop's back edge.
    let cases: &[&str] = &[
        "fn main() { return; let x = 1; print(x); }\n",
        "fn f() -> Int { return 1; 2 } fn main() { print(f()); }\n",
        "fn main() { loop { break; let y = 2; print(y); } }\n",
        "fn g() -> Int { 1 } fn main() { return; g(); }\n",
        "fn main() { return; { let z = 3; print(z); } }\n",
        "fn f() -> Int { loop { return 1; } 2 } fn main() { print(f()); }\n",
        "fn g() -> Int { 1 } fn f() -> Int { return 1; g() } fn main() { print(f()); }\n",
        "fn g() -> Int { 1 } fn main() { return; while false { g(); } }\n",
        "fn main() { let x = 1; let mut i = 0; while i < x { i = i + 1; } print(i); }\n",
        "fn main() { let mut i = 0; while i < 3 { let k = i * 2; i = i + 1; print(k); } }\n",
        "fn main() { let mut i = 0; loop { let n = i + 1; print(n); i = i + 1; if i == 2 { break; } } }\n",
        "fn main() { let mut i = 0; while i < 2 { let p = i; i = i + 1; let mut j = 0; while j < 2 { let q = j; j = j + 1; print(p + q); } } }\n",
    ];
    let dir = TempDir::new("cli-invariants");
    for (index, source) in cases.iter().enumerate() {
        let name = format!("case{index}.rf");
        let input = write_source(&dir, &name, source);
        let output = format!("prog{index}");
        let run = reef(&dir, &["build", &input, "-o", &output]);
        let stderr = run.err();
        assert!(
            !stderr.contains("panicked") && !stderr.contains("overflowed"),
            "{name} reached an internal compiler panic:\n{stderr}"
        );
        // These are valid programs: on the supported host each must build and
        // run, not merely avoid a panic. An internal error (status 1) or a
        // link failure must fail the test instead of passing it.
        if supported() {
            assert_eq!(run.status, 0, "{name} did not build:\n{stderr}");
            assert_eq!(run.out(), "", "{name}: a successful build wrote stdout");
            assert_eq!(stderr, "", "{name}: a successful build wrote stderr");
            assert!(
                dir.join(&output).is_file(),
                "{name}: no output program was written"
            );
            let built = run_program(&dir.join(&output));
            assert_eq!(built.status, 0, "{name}: the program failed");
            assert!(built.stderr.is_empty(), "{name}: the program wrote stderr");
        } else {
            assert_driver_error(&run, "unsupported host");
        }
    }
}

// REQ-078: a deeply nested program is rejected with a diagnostic instead of
// crashing the compiler. The limit is far above ordinary source text, so a
// program under it still builds.

#[test]
fn deeply_nested_expressions_report_the_nesting_limit() {
    let dir = TempDir::new("cli-deep-nesting");
    let over = reef::parser::MAX_NESTING_DEPTH as usize + 200;
    let paren = format!(
        "fn main() {{\n    print({}true{});\n}}\n",
        "(".repeat(over),
        ")".repeat(over)
    );
    let nested_block = format!(
        "fn main() {{\n    {}{}\n}}\n",
        "{ ".repeat(over),
        " }".repeat(over)
    );
    // A prefix-operator chain builds the same deep tree even though it is
    // parsed iteratively, so it must hit the bound too rather than fail while
    // the tree is dropped.
    let unary = format!("fn main() {{\n    print({}true);\n}}\n", "!".repeat(over));
    // A left-associative chain folds one level of tree per operator without
    // adding a parser frame.
    let mut add = String::from("fn main() {\n    let x = 1");
    for _ in 0..over {
        add.push_str(" + 1");
    }
    add.push_str(";\n    print(x);\n}\n");
    // Prefix operators around a nested operand: the outer operators hold their
    // budget while the operand is parsed, so the two cannot be spent twice.
    let compound = format!(
        "fn main() {{\n    let x = {}{}{}true{};\n    print(x);\n}}\n",
        "!".repeat(over / 2),
        "!".repeat(over / 2),
        "(".repeat(over),
        ")".repeat(over)
    );
    for (name, source) in [
        ("paren.rf", paren),
        ("blocks.rf", nested_block),
        ("unary.rf", unary),
        ("add.rf", add),
        ("compound.rf", compound),
    ] {
        let input = write_source(&dir, name, &source);
        let run = reef(&dir, &["build", &input, "-o", "deep.out"]);
        let stderr = run.err();
        assert!(
            !stderr.contains("overflowed") && !stderr.contains("panicked"),
            "{name}: the compiler crashed instead of reporting an error:\n{stderr}"
        );
        assert_eq!(run.status, 1, "{name}: stderr:\n{stderr}");
        assert!(
            stderr.contains("error[E0204]"),
            "{name}: expected E0204, got:\n{stderr}"
        );
        assert!(
            !dir.join("deep.out").exists(),
            "{name}: a rejected build wrote an output"
        );
    }

    // The deepest program that still parses goes through the whole pipeline:
    // parse, check, generate, and drop. Derive its depth from the limit rather
    // than guessing, so the boundary itself is what gets exercised. A value in
    // a `let` initializer uses one level before its own parentheses begin, and
    // the `let` statement inside a block uses another, so the deepest source
    // depth that still parses is the limit minus those two.
    let deepest = reef::parser::MAX_NESTING_DEPTH as usize - 2;
    let accepted = format!(
        "fn main() {{\n    let x = {}true{};\n    print(x);\n}}\n",
        "(".repeat(deepest),
        ")".repeat(deepest)
    );
    let input = write_source(&dir, "accepted.rf", &accepted);
    let run = reef(&dir, &["build", &input, "-o", "accepted.out"]);
    let stderr = run.err();
    assert!(
        !stderr.contains("overflowed") && !stderr.contains("panicked"),
        "a program at the allowed depth crashed the compiler:\n{stderr}"
    );
    assert!(
        !stderr.contains("error[E0204]"),
        "a program inside the bound was rejected:\n{stderr}"
    );
    // On a supported host the accepted program must really build and be
    // executable; on any other host the only acceptable outcome is the
    // unsupported-host driver error, since the backend is Linux-only.
    assert_build_accepted(&dir, "accepted", "accepted.out", &run);

    // One parenthesis more than the accepted depth opens the level past the
    // bound, so the boundary is pinned on both sides by the real binary.
    let over = deepest + 1;
    let rejected = format!(
        "fn main() {{\n    let x = {}true{};\n    print(x);\n}}\n",
        "(".repeat(over),
        ")".repeat(over)
    );
    let input = write_source(&dir, "rejected.rf", &rejected);
    let run = reef(&dir, &["build", &input, "-o", "rejected.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().contains("error[E0204]"),
        "one level past the bound must be rejected:\n{}",
        run.err()
    );
    assert!(
        !dir.join("rejected.out").exists(),
        "a rejected build wrote an output"
    );

    // A shallow program still parses.
    let under = 100usize;
    let ok = format!(
        "fn main() {{\n    print({}true{});\n}}\n",
        "(".repeat(under),
        ")".repeat(under)
    );
    let input = write_source(&dir, "under.rf", &ok);
    let run = reef(&dir, &["build", &input, "-o", "under.out"]);
    assert!(
        !run.err().contains("error[E0204]"),
        "a shallow program was rejected:\n{}",
        run.err()
    );
    assert_build_accepted(&dir, "under", "under.out", &run);
}

// REQ-041: the bound counts the height of the syntax tree, not the parser
// calls that built it. A fold wraps the taller of its operands, so a tall
// group on the left of an operator still counts when the operator wraps it,
// and a completed left operand does not count against a later right operand.
// Each row sits on one side of the boundary.

#[test]
fn nesting_limit_counts_the_height_of_the_tree() {
    let dir = TempDir::new("cli-nesting-height");

    // A 510-operator left chain is 1 block + 1 expression + 510 folds = 512.
    let chain = |operators: usize| -> String {
        let mut source = String::from("fn main() { let x = 1");
        for _ in 0..operators {
            source.push_str(" + 1");
        }
        source.push_str("; }");
        source
    };

    let mut cases: Vec<(String, String, bool)> = vec![
        ("add-510".into(), chain(510), true),
        ("add-511".into(), chain(511), false),
    ];

    // The last operand being `-1` adds one level only on the right arm,
    // which is shorter than the 510-fold left arm: still 512.
    let mut terminal = String::from("fn main() { let x = 1");
    for _ in 0..509 {
        terminal.push_str(" + 1");
    }
    terminal.push_str(" + -1; }");
    cases.push(("terminal-neg".into(), terminal.clone(), true));
    // The same value moved one position earlier: also 512.
    let mut control = String::from("fn main() { let x = 1");
    for _ in 0..508 {
        control.push_str(" + 1");
    }
    control.push_str(" + -1 + 1; }");
    cases.push(("terminal-neg-control".into(), control, true));

    // A group 509 additions tall, wrapped by 509 further folds: the left
    // group still counts through the parentheses, so the tree is far past
    // the bound.
    let inner = format!("(1{})", " + 1".repeat(509));
    cases.push((
        "grouped-left".into(),
        format!("fn main() {{ let x = {inner}{}; }}", " + 1".repeat(509)),
        false,
    ));

    // 510 prefix operators on the left of a fold: block + expression + 510
    // prefixes + the fold is 513 levels, so the fold is refused. 509 fits.
    cases.push((
        "prefix-left-510".into(),
        format!("fn main() {{ let x = {}1 + 1; }}", "-".repeat(510)),
        false,
    ));
    cases.push((
        "prefix-left-509".into(),
        format!("fn main() {{ let x = {}1 + 1; }}", "-".repeat(509)),
        true,
    ));
    cases.push((
        "prefix-right-510".into(),
        format!("fn main() {{ let x = 1 + {}1; }}", "-".repeat(510)),
        false,
    ));
    cases.push((
        "prefix-right-509".into(),
        format!("fn main() {{ let x = 1 + {}1; }}", "-".repeat(509)),
        true,
    ));

    // A 510-operator prefix chain is accepted on its own, but a binary fold
    // that wraps it is one level more than the bound.
    cases.push((
        "unary-then-and-510".into(),
        format!("fn main() {{ let x = {}true && true; }}", "!".repeat(510)),
        false,
    ));
    cases.push((
        "unary-then-and-509".into(),
        format!("fn main() {{ let x = {}true && true; }}", "!".repeat(509)),
        true,
    ));

    // The earlier folds of a chain belong to the left subtree only: with 509
    // parentheses around the last operand the tree is 512 levels, not more.
    cases.push((
        "adds-509-parens".into(),
        format!(
            "fn main() {{ let x = 1 + 1 + {}1{}; }}",
            "(".repeat(509),
            ")".repeat(509)
        ),
        true,
    ));
    cases.push((
        "adds-510-parens".into(),
        format!(
            "fn main() {{ let x = 1 + 1 + {}1{}; }}",
            "(".repeat(510),
            ")".repeat(510)
        ),
        false,
    ));

    // Prefix operators and parentheses share the same budget: neither count
    // alone reaches the bound, but together they do.
    cases.push((
        "compound-300-210".into(),
        format!(
            "fn main() {{ let x = {}{}true{}; }}",
            "!".repeat(300),
            "(".repeat(210),
            ")".repeat(210)
        ),
        true,
    ));
    cases.push((
        "compound-300-211".into(),
        format!(
            "fn main() {{ let x = {}{}true{}; }}",
            "!".repeat(300),
            "(".repeat(211),
            ")".repeat(211)
        ),
        false,
    ));

    // A parenthesised operand at the end of a 510-fold chain adds one level
    // above the folds: the group is 1 level, so the tree is still 512.
    let mut right = String::from("fn main() { let x = 1");
    for _ in 0..509 {
        right.push_str(" + 1");
    }
    right.push_str(" + (1); }");
    cases.push(("right-group".into(), right, true));

    for (name, source, accepted) in &cases {
        let input = write_source(&dir, &format!("{name}.rf"), source);
        let output = format!("{name}.out");
        let run = reef(&dir, &["build", &input, "-o", &output]);
        let stderr = run.err();
        assert!(
            !stderr.contains("overflowed") && !stderr.contains("panicked"),
            "{name}: the compiler crashed:\n{stderr}"
        );
        if *accepted {
            assert!(
                !stderr.contains("error[E0204]"),
                "{name}: a program inside the bound was rejected:\n{stderr}"
            );
            assert_build_accepted(&dir, name, &output, &run);
        } else {
            assert_eq!(run.status, 1, "{name}: stderr:\n{stderr}");
            assert!(
                stderr.contains("error[E0204]"),
                "{name}: expected E0204, got:\n{stderr}"
            );
            assert!(
                !dir.join(&output).exists(),
                "{name}: a rejected build wrote an output"
            );
        }
    }
}

// REQ-041, REQ-071, REQ-075: the nesting diagnostic is reported at the first
// token that would open a level past the bound. Mixed shapes (a full left
// subtree wrapped by a fold, a trailing prefix chain, a long left-associative
// chain) must report that token's exact line and column in both the text and
// the JSON rendering, so the position cannot drift to an operand or a later
// leaf without a test failing.

#[test]
fn nesting_limit_reports_the_exact_offending_token() {
    // Each source is one line, "fn main() { let x = " being 20 characters.
    // The columns are the refused token's one-based position: the "+" after
    // 510 minus signs and a 1 (533), the 510th "-" of the right prefix
    // chain (534), and the 511th "+" of the addition chain (2063).
    let cases: Vec<(&str, String, usize)> = vec![
        (
            "minus-left-fold",
            format!("fn main() {{ let x = {}1 + 1; }}", "-".repeat(510)),
            533,
        ),
        (
            "right-prefix-510",
            format!("fn main() {{ let x = 1 + {}1; }}", "-".repeat(510)),
            534,
        ),
        (
            "add-chain-511",
            format!("fn main() {{ let x = 1{}; }}", " + 1".repeat(511)),
            2063,
        ),
    ];
    let dir = TempDir::new("cli-nesting-position");
    for (name, source, column) in &cases {
        assert!(source.is_ascii() && !source.contains('\n'), "{name}");
        let input = write_source(&dir, &format!("{name}.rf"), source);
        let output = format!("{name}.out");
        let text = reef(&dir, &["build", &input, "-o", &output]);
        assert_eq!(text.status, 1, "{name}: stderr:\n{}", text.err());
        assert_eq!(text.out(), "", "{name}");
        let want_line =
            format!("{name}.rf:1:{column}: error[E0204]: expression or block nests too deeply\n");
        assert!(
            text.err().starts_with(&want_line),
            "{name}: expected {want_line:?}, got {:?}",
            text.err()
        );
        assert_eq!(
            text.err().lines().count(),
            3,
            "{name}: text diagnostic must be three lines: {:?}",
            text.err()
        );
        assert!(
            !dir.join(&output).exists(),
            "{name}: a rejected build wrote an output"
        );

        // REQ-075: the JSON form carries the same code, file, line, and column.
        let json = reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", &output],
        );
        assert_eq!(json.status, 1, "{name}: stderr:\n{}", json.err());
        assert_eq!(json.out(), "", "{name}");
        let json_line = format!(
            "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0204\",\"file\":\"{name}.rf\",\"line\":1,\"column\":{column},\"message\":\"expression or block nests too deeply\","
        );
        assert!(
            json.err().starts_with(&json_line),
            "{name}: unexpected JSON: {:?}",
            json.err()
        );
        assert_eq!(
            json.err().lines().count(),
            1,
            "{name}: JSON diagnostic must be one line: {:?}",
            json.err()
        );
        assert!(
            !dir.join(&output).exists(),
            "{name}: a rejected JSON build wrote an output"
        );
    }

    // Control: 509 minus signs then `1 + 1` stays inside the bound (block 1 +
    // expression 1 + 509 prefixes + fold 1 = 512 levels).
    let control = format!("fn main() {{ let x = {}1 + 1; }}", "-".repeat(509));
    let input = write_source(&dir, "control.rf", &control);
    let run = reef(&dir, &["build", &input, "-o", "control.out"]);
    assert!(
        !run.err().contains("error[E0204]"),
        "a program inside the bound was rejected: {:?}",
        run.err()
    );
    assert_build_accepted(&dir, "control", "control.out", &run);
}

// REQ-013, REQ-041: at the nesting bound, a token that cannot open a level
// is an ordinary syntax error (E0201) at that token, not E0204. Only a
// construct that would actually open the 513th level (a block's `{`, an
// expression's first token, a prefix operator, a binary fold) is E0204.
// The last row is a block that does open the level and is refused as E0204.

#[test]
fn nesting_bound_prefers_syntax_errors_over_the_depth_limit() {
    let cases: &[(&str, &str, &str, usize)] = &[
        ("equals", "= 1;", "expected an expression, found `=`", 523),
        (
            "let-semicolon",
            "let x = ;",
            "expected an expression, found `;`",
            531,
        ),
        (
            "loop-semicolon",
            "loop ;",
            "expected `{` to start a block, found `;`",
            528,
        ),
    ];
    let dir = TempDir::new("cli-nesting-syntax");
    for (name, body, message, column) in cases {
        // One line so the column is the token's one-based position.
        let source = format!("fn main() {}{}{}", "{".repeat(512), body, "}".repeat(512));
        let input = write_source(&dir, &format!("{name}.rf"), &source);
        let output = format!("{name}.out");
        let text = reef(&dir, &["build", &input, "-o", &output]);
        assert_eq!(text.status, 1, "{name}: stderr:\n{}", text.err());
        let want = format!("{name}.rf:1:{column}: error[E0201]: {message}\n");
        assert!(
            text.err().starts_with(&want),
            "{name}: expected {want:?}, got {:?}",
            text.err()
        );
        assert_eq!(text.err().lines().count(), 3, "{name}: {:?}", text.err());

        let json = reef(
            &dir,
            &["build", "--error-format=json", &input, "-o", &output],
        );
        assert_eq!(json.status, 1, "{name}: stderr:\n{}", json.err());
        let json_line = format!(
            "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0201\",\"file\":\"{name}.rf\",\"line\":1,\"column\":{column},\"message\":"
        );
        assert!(
            json.err().starts_with(&json_line),
            "{name}: unexpected JSON: {:?}",
            json.err()
        );
        assert!(
            !dir.join(&output).exists(),
            "{name}: a rejected build wrote an output"
        );
    }

    // `loop {}` at the bound does open one more block, so it is E0204 at the
    // inner `{` (column 528), with block-specific help (reduce nested blocks).
    let source = format!("fn main() {}loop {{}}{}", "{".repeat(512), "}".repeat(512));
    let input = write_source(&dir, "loop-block.rf", &source);
    let run = reef(&dir, &["build", &input, "-o", "loop-block.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().starts_with(
            "loop-block.rf:1:528: error[E0204]: expression or block nests too deeply\n"
        ),
        "unexpected diagnostic: {:?}",
        run.err()
    );
    assert!(
        run.err().contains("reduce the number of nested blocks"),
        "a block nesting error should suggest reducing blocks: {:?}",
        run.err()
    );
    // when the 512 open levels are blocks, a literal after
    // them is the 513th level; the help names the outer blocks because a
    // literal has nothing to simplify or split. Dropping one nested block
    // makes the same statement fit.
    let block_leaf = format!(
        "fn main() {}{}{}",
        "{".repeat(512),
        "let x = 1;",
        "}".repeat(512)
    );
    let leaf_input = write_source(&dir, "leaf.rf", &block_leaf);
    let leaf_run = reef(&dir, &["build", &leaf_input, "-o", "leaf.out"]);
    assert_eq!(leaf_run.status, 1, "stderr:\n{}", leaf_run.err());
    assert!(
        leaf_run.err().contains("error[E0204]"),
        "unexpected diagnostic: {:?}",
        leaf_run.err()
    );
    assert!(
        leaf_run
            .err()
            .contains("reduce the number of nested blocks"),
        "a leaf past a full block stack should name fewer blocks: {:?}",
        leaf_run.err()
    );
    let fits = format!(
        "fn main() {}{}{}",
        "{".repeat(511),
        "let x = 1;",
        "}".repeat(511)
    );
    let fits_input = write_source(&dir, "leaffits.rf", &fits);
    let fits_run = reef(&dir, &["build", &fits_input, "-o", "leaffits.out"]);
    assert!(
        !fits_run.err().contains("error[E0204]"),
        "511 blocks with a let should be inside the bound: {:?}",
        fits_run.err()
    );
    assert_build_accepted(&dir, "leaffits", "leaffits.out", &fits_run);

    // An expression-depth error keeps the expression help.
    let expr_source = format!("fn main() {{ let x = {}1; }}", "(".repeat(512));
    let expr_input = write_source(&dir, "parens.rf", &expr_source);
    let expr_run = reef(&dir, &["build", &expr_input, "-o", "parens.out"]);
    assert!(
        expr_run.err().contains("simplify the expression"),
        "an expression nesting error should suggest simplifying: {:?}",
        expr_run.err()
    );

    // An empty body and a bare `return;` inside 512 blocks open no new level
    // and stay inside the bound: on the supported host the build must exit 0
    // with silent streams and produce the output.
    for (name, body) in [("empty", ""), ("return", "return;")] {
        let source = format!("fn main() {}{}{}", "{".repeat(512), body, "}".repeat(512));
        let input = write_source(&dir, &format!("{name}.rf"), &source);
        let output = format!("{name}.out");
        let run = reef(&dir, &["build", &input, "-o", &output]);
        assert!(
            !run.err().contains("error[E0204]") && !run.err().contains("error[E0201]"),
            "{name}: a program inside the bound was rejected: {:?}",
            run.err()
        );
        assert_build_accepted(&dir, name, &output, &run);
    }
}

// REQ-041: a call counts one level above its tallest argument, and an
// enclosing fold adds its own level above the taller operand. The 510/511
// nested-call boundary and both argument orders of `pick` are checked with
// the exact text and JSON location of the refused token, and each accepted
// side must really build on a supported host.

#[test]
fn nesting_limit_counts_call_arguments_by_the_tallest() {
    let dir = TempDir::new("cli-nesting-calls");

    // `let x = id(id(...(1)...));`: block + initializer + 510 calls = 512
    // levels. With 511 calls the 511th `id(` would be the 513th level; the
    // refused token is the argument's first token, the literal `1`, at line 2
    // column 1554 (`fn main() { let x = ` is 20 characters and each `id(` is
    // 3, so 20 + 3 * 510 + 4 = 1554).
    let nested_id = |n: usize| {
        format!(
            "fn id(x: Int) -> Int {{ x }}\nfn main() {{ let x = {}1{}; }}",
            "id(".repeat(n),
            ")".repeat(n)
        )
    };
    for (name, n, accepted, column) in [
        ("call-510", 510, true, 0usize),
        ("call-511", 511, false, 1554usize),
    ] {
        let source = nested_id(n);
        let input = write_source(&dir, &format!("{name}.rf"), &source);
        let output = format!("{name}.out");
        let run = reef(&dir, &["build", &input, "-o", &output]);
        if accepted {
            assert!(
                !run.err().contains("error[E0204]"),
                "{name}: a program inside the bound was rejected:\n{}",
                run.err()
            );
            assert_build_accepted(&dir, name, &output, &run);
        } else {
            assert_nesting_refusal(&dir, name, 2, column, &output, &run);
        }
    }

    // `let x = pick(id(...(1)...), 0) + 1;` and the swapped order: block +
    // initializer + 508 `id` calls + `pick` call (one level above its tallest
    // argument) = 512, accepted. With 509 `id` calls the `pick` call reaches
    // level 512 and the `+` fold would be the 513th level, so E0204 is
    // reported at the `+` (line 3, column 2068) whichever argument is tall:
    // the check must use the tallest argument, not the last one.
    let pick = |n: usize, deep_first: bool| {
        let ids = format!("{}1{}", "id(".repeat(n), ")".repeat(n));
        let args = if deep_first {
            format!("{ids}, 0")
        } else {
            format!("0, {ids}")
        };
        format!(
            "fn id(x: Int) -> Int {{ x }}\nfn pick(a: Int, b: Int) -> Int {{ a }}\nfn main() {{ let x = pick({args}) + 1; }}"
        )
    };
    for (name, n, deep_first, accepted, column) in [
        ("pick-first-508", 508, true, true, 0usize),
        ("pick-first-509", 509, true, false, 2068usize),
        ("pick-second-508", 508, false, true, 0usize),
        ("pick-second-509", 509, false, false, 2068usize),
    ] {
        let source = pick(n, deep_first);
        let input = write_source(&dir, &format!("{name}.rf"), &source);
        let output = format!("{name}.out");
        let run = reef(&dir, &["build", &input, "-o", &output]);
        if accepted {
            assert!(
                !run.err().contains("error[E0204]"),
                "{name}: a program inside the bound was rejected:\n{}",
                run.err()
            );
            assert_build_accepted(&dir, name, &output, &run);
        } else {
            assert_nesting_refusal(&dir, name, 3, column, &output, &run);
        }
    }
}

// REQ-041: a call inside a run of blocks puts its argument at the level past
// the bound. Reducing one block keeps the call, while splitting the argument
// into a `let` cannot help, so the help must name the blocks.
// 510 blocks build; 511 report E0204 at the argument on line 2, and the
// control with one fewer block builds too.

#[test]
fn nesting_limit_names_blocks_when_only_blocks_can_be_reduced() {
    let dir = TempDir::new("cli-nesting-blocks");
    let source = |n: usize| {
        format!(
            "fn f(x: Int) {{ }}
fn main() {}{}f(1);{}",
            "{".repeat(n),
            "",
            "}".repeat(n)
        )
    };
    // 510 blocks: the call is at level 511 and the argument at 512.
    let input = write_source(&dir, "blocks-510.rf", &source(510));
    let run = reef(&dir, &["build", &input, "-o", "blocks-510.out"]);
    assert!(
        !run.err().contains("error[E0204]"),
        "blocks-510: a program inside the bound was rejected:
{}",
        run.err()
    );
    assert_build_accepted(&dir, "blocks-510", "blocks-510.out", &run);

    // 511 blocks: the argument `1` at line 2 is the level past the bound.
    // `fn main() ` is 10 characters and 511 braces precede the call, so the
    // argument sits after `fn main() {` * 511 + `f(` = 10 + 511 + 2 = 523
    // characters, at column 524.
    let input = write_source(&dir, "blocks-511.rf", &source(511));
    let run = reef(&dir, &["build", &input, "-o", "blocks-511.out"]);
    assert_nesting_refusal(&dir, "blocks-511", 2, 524, "blocks-511.out", &run);
    assert!(
        run.err().contains("reduce the number of nested blocks"),
        "the help must name the blocks: {:?}",
        run.err()
    );
    assert!(
        !run.err().contains("split it into intermediate"),
        "the help must not suggest a `let` split that cannot help: {:?}",
        run.err()
    );

    // 513 nested blocks starting at the function body need one
    // block removed, not two, because the function's own body is one of the
    // 513 open blocks. And 511 parentheses around a value in a let are an
    // expression nesting, so the help suggests simplifying the expression
    // rather than removing blocks.
    let blocks513 = format!("fn main() {}", "{".repeat(513));
    let blocks513 = format!("{}{}", blocks513, "}".repeat(513));
    let input = write_source(&dir, "blocks-513.rf", &blocks513);
    let run = reef(&dir, &["build", &input, "-o", "blocks-513.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err()
            .contains("reduce the number of nested blocks by at least 1,"),
        "513 blocks need one block removed: {:?}",
        run.err()
    );
    assert!(
        !run.err().contains("by at least 2"),
        "the help must not overcount: {:?}",
        run.err()
    );
    // the count belongs to the first refusal, not to the whole
    // input. 514 nested blocks are refused at the same 513th `{` as 513 of
    // them, and the help names the same one block: the compiler stops at the
    // first level past the bound instead of counting the rest of the file.
    // The 513th `{` is the 523rd character of line 1 (`fn main() ` is 10
    // characters), and stderr has the same three lines as the 513-block case.
    let blocks514 = format!("fn main() {}{}", "{".repeat(514), "}".repeat(514));
    let input = write_source(&dir, "blocks-514.rf", &blocks514);
    let run = reef(&dir, &["build", &input, "-o", "blocks-514.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().starts_with("blocks-514.rf:1:523: error[E0204]:"),
        "514 blocks are refused at the 513th brace: {:?}",
        run.err()
    );
    assert!(
        run.err()
            .contains("reduce the number of nested blocks by at least 1,"),
        "the count describes the first refusal, not the whole file: {:?}",
        run.err()
    );
    assert!(
        !dir.join("blocks-514.out").exists(),
        "a rejected build wrote an output"
    );
    let parens = format!(
        "fn main() {{ let x = {}true{}; }}",
        "(".repeat(511),
        ")".repeat(511)
    );
    let input = write_source(&dir, "parens-511.rf", &parens);
    let run = reef(&dir, &["build", &input, "-o", "parens-511.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().contains("simplify the expression"),
        "a parenthesised expression past the bound must suggest simplifying it: {:?}",
        run.err()
    );
    assert!(
        !run.err().contains("reduce the number of nested blocks"),
        "parentheses are not blocks: {:?}",
        run.err()
    );

    // 511 blocks with `let x = (1);` refuse the group's `(`,
    // an expression construct of its own, so the help names simplifying the
    // expression rather than removing blocks; `let x = 1;` still parses, and
    // the argument leaf `f(1)` still names the blocks.
    let block_group = format!(
        "fn main() {}{}{}",
        "{".repeat(511),
        "let x = (1);",
        "}".repeat(511)
    );
    let input = write_source(&dir, "blocks-511-group.rf", &block_group);
    let run = reef(&dir, &["build", &input, "-o", "blocks-511-group.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().contains("simplify the expression"),
        "a group past the bound must suggest simplifying it: {:?}",
        run.err()
    );
    assert!(
        !run.err().contains("reduce the number of nested blocks"),
        "a parenthesised group is not a block: {:?}",
        run.err()
    );
    let block_leaf = format!(
        "fn main() {}{}{}",
        "{".repeat(511),
        "let x = 1;",
        "}".repeat(511)
    );
    let input = write_source(&dir, "blocks-511-leaf.rf", &block_leaf);
    let run = reef(&dir, &["build", &input, "-o", "blocks-511-leaf.out"]);
    assert!(
        !run.err().contains("error[E0204]"),
        "511 blocks with a literal leaf should be inside the bound: {:?}",
        run.err()
    );
    let call_leaf = format!(
        "fn f(x: Int) {{ }}
fn main() {}{}{}",
        "{".repeat(511),
        "f(1);",
        "}".repeat(511)
    );
    let input = write_source(&dir, "blocks-511-call.rf", &call_leaf);
    let run = reef(&dir, &["build", &input, "-o", "blocks-511-call.out"]);
    assert_eq!(run.status, 1, "stderr:\n{}", run.err());
    assert!(
        run.err().contains("reduce the number of nested blocks"),
        "the argument leaf must still name the blocks: {:?}",
        run.err()
    );

    // One fewer block still builds: the suggested edit is the fix.
    let input = write_source(&dir, "blocks-510-again.rf", &source(510));
    let run = reef(&dir, &["build", &input, "-o", "blocks-510-again.out"]);
    assert_build_accepted(&dir, "blocks-510-again", "blocks-510-again.out", &run);
}

/// Asserts that a build and its JSON twin both refuse `output` with E0204 at
/// the exact line and column, each leaving no output behind (REQ-041,
/// REQ-071, REQ-075).
fn assert_nesting_refusal(
    dir: &TempDir,
    name: &str,
    line: usize,
    column: usize,
    output: &str,
    run: &Run,
) {
    assert_eq!(run.status, 1, "{name}: stderr:\n{}", run.err());
    assert_eq!(run.out(), "", "{name}: a rejected build wrote to stdout");
    let want =
        format!("{name}.rf:{line}:{column}: error[E0204]: expression or block nests too deeply\n");
    assert!(
        run.err().starts_with(&want),
        "{name}: expected {want:?}, got {:?}",
        run.err()
    );
    assert_eq!(
        run.err().lines().count(),
        3,
        "{name}: text diagnostic must be three lines: {:?}",
        run.err()
    );
    assert!(
        !dir.join(output).exists(),
        "{name}: a rejected build wrote an output"
    );

    let input = format!("{name}.rf");
    let json = reef(dir, &["build", "--error-format=json", &input, "-o", output]);
    assert_eq!(json.status, 1, "{name}: JSON stderr:\n{}", json.err());
    assert_eq!(
        json.out(),
        "",
        "{name}: a rejected JSON build wrote to stdout"
    );
    let json_want = format!(
        "{{\"diagnostics\":[{{\"severity\":\"error\",\"code\":\"E0204\",\"file\":\"{name}.rf\",\"line\":{line},\"column\":{column},\"message\":\"expression or block nests too deeply\","
    );
    assert!(
        json.err().starts_with(&json_want),
        "{name}: unexpected JSON: {:?}",
        json.err()
    );
    assert_eq!(
        json.err().matches('\n').count(),
        1,
        "{name}: JSON diagnostic must be one line: {:?}",
        json.err()
    );
    assert!(
        !dir.join(output).exists(),
        "{name}: a rejected JSON build wrote an output"
    );
}

// REQ-085: an argument that is not valid UTF-8 is a usage error, not a panic.
// The usage text is the one for the command line being parsed: the three-line
// top-level summary for a top-level argument, and the single build usage line
// when the command is `reef build`, whatever position the bad argument is in.

#[cfg(unix)]
#[test]
fn non_utf8_argument_is_a_usage_error() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = TempDir::new("cli-non-utf8");
    let bad_path = || OsString::from_vec(vec![b'x', 0xFF]);
    let bad_option = || OsString::from_vec(vec![b'-', b'o', b'x', 0xFF]);

    let run = |args: &[OsString]| {
        Command::new(env!("CARGO_BIN_EXE_reef"))
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("run reef")
    };

    // Top-level: a non-UTF-8 argv[1] is an unknown top-level argument.
    let output = run(&[bad_path()]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error: argument is not valid UTF-8\n{TOP_USAGE}\n")
    );
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    assert!(output.stdout.is_empty());

    // `reef build <bad>`: the input path argument is not valid UTF-8; the
    // error line is followed by the one-line build usage, not the top-level
    // three-line summary.
    let output = run(&[OsString::from("build"), bad_path()]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error: argument is not valid UTF-8\n{BUILD_USAGE}\n")
    );
    assert!(output.stdout.is_empty());

    // `reef build -o <bad> hello.rf`: a non-UTF-8 option value under build.
    let output = run(&[
        OsString::from("build"),
        OsString::from("-o"),
        bad_path(),
        OsString::from("hello.rf"),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error: argument is not valid UTF-8\n{BUILD_USAGE}\n")
    );
    assert!(output.stdout.is_empty());

    // `reef build <bad with -o prefix>`: the invalid byte is inside an
    // option token itself.
    let output = run(&[OsString::from("build"), bad_option()]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("error: argument is not valid UTF-8\n{BUILD_USAGE}\n")
    );
    assert!(output.stdout.is_empty());

    assert_eq!(dir.entries(), Vec::<String>::new());
}

// REQ-001, REQ-077: a source file whose bytes are not valid UTF-8 is an
// unreadable input, not a source diagnostic: the build fails with a one-line
// driver error and status 1 for both text and JSON, leaves an existing output
// alone, and never decodes the invalid byte with a replacement character.

#[test]
fn invalid_utf8_source_is_a_driver_error() {
    let dir = TempDir::new("cli-invalid-utf8-source");
    let mut lone = b"fn main() {\n    // ".to_vec();
    lone.push(0xFF);
    lone.extend_from_slice(b"\n    print(\"ok\");\n}\n");
    // Truncated UTF-8 sequence: a two-byte lead without its continuation.
    let truncated = b"fn main() {\n    // \xC3\n    print(\"ok\");\n}\n".to_vec();

    for (name, bytes) in [("lone.rf", lone), ("truncated.rf", truncated)] {
        fs::write(dir.join(name), &bytes).expect("write invalid UTF-8 source");
        fs::write(dir.join("prog"), b"keep\n").expect("write sentinel output");

        // Text format (the default): one driver-error line, no source
        // diagnostic, the sentinel output unchanged.
        let run = reef(&dir, &["build", name, "-o", "prog"]);
        assert_driver_error(&run, &format!("cannot read `{name}`"));
        assert!(
            !run.err().contains("error[E"),
            "an encoding failure produced a source diagnostic: {:?}",
            run.err()
        );
        assert!(
            !run.err().contains("\u{FFFD}"),
            "the invalid byte leaked as a replacement character: {:?}",
            run.err()
        );
        assert_eq!(
            fs::read(dir.join("prog")).expect("read sentinel output"),
            b"keep\n",
            "a failed encoding build changed the existing output"
        );

        // JSON format selects diagnostics, not driver errors: still one text
        // line starting with `error: `.
        let json = reef(&dir, &["build", name, "-o", "prog", "--error-format=json"]);
        assert_driver_error(&json, &format!("cannot read `{name}`"));
        assert!(
            !json.err().starts_with('{'),
            "an encoding failure was rendered as JSON: {:?}",
            json.err()
        );
        assert_eq!(
            fs::read(dir.join("prog")).expect("read sentinel output"),
            b"keep\n",
            "a failed JSON encoding build changed the existing output"
        );
    }
    assert_eq!(
        dir.entries(),
        vec!["lone.rf", "prog", "truncated.rf"],
        "a failed encoding build left unexpected files"
    );
}

// REQ-081: an output path that is the input file must not overwrite the source.

#[test]
fn output_path_must_not_be_the_input() {
    require_linux!();
    let dir = TempDir::new("cli-same-input");
    let input = copy_fixture(&dir, "hello.rf");
    let before = fs::read(dir.join(&input)).expect("read source");
    let run = reef(&dir, &["build", &input, "-o", &input]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(run.out(), "");
    assert!(run.err().starts_with("error: output path"));
    assert_eq!(fs::read(dir.join(&input)).expect("read source"), before);
    let run = reef(&dir, &["build", &input, "-o", "./hello.rf"]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert_eq!(fs::read(dir.join(&input)).expect("read source"), before);
    assert_eq!(dir.entries(), vec!["hello.rf"]);
}

// REQ-081: an existing output that is not a regular file is never replaced.
// A FIFO, a Unix socket, and a directory are each refused; each keeps its
// type and its device/inode identity, and the build leaves no scratch file
// behind.

#[cfg(unix)]
#[test]
fn special_output_file_is_refused() {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    use std::os::unix::net::UnixListener;

    require_linux!();
    let dir = TempDir::new("cli-special-output");
    let input = copy_fixture(&dir, "hello.rf");
    let fifo = dir.join("pipe");
    let status = Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("run mkfifo");
    assert!(status.success());
    let socket = dir.join("sock");
    // The listener stays open for the whole test so the socket keeps its
    // type and identity while the build tries to replace it.
    let listener = UnixListener::bind(&socket).expect("bind Unix socket");
    let folder = dir.join("folder");
    fs::create_dir(&folder).expect("create output directory");

    for (name, kind) in [
        ("pipe", "fifo"),
        ("sock", "socket"),
        ("folder", "directory"),
    ] {
        let path = dir.join(name);
        let before = fs::symlink_metadata(&path).expect("output metadata");
        let run = reef(&dir, &["build", &input, "-o", name]);
        assert_eq!(run.status, 1, "{name}: stderr: {}", run.err());
        assert_eq!(run.out(), "", "{name}: a refused build wrote to stdout");
        assert!(
            run.err().starts_with("error: cannot write output file"),
            "{name}: unexpected error: {:?}",
            run.err()
        );
        assert_eq!(
            run.err().lines().count(),
            1,
            "{name}: the refusal must be one line: {:?}",
            run.err()
        );
        let after = fs::symlink_metadata(&path).expect("output metadata after");
        let file_type = after.file_type();
        match kind {
            "fifo" => assert!(file_type.is_fifo(), "{name}: the FIFO changed type"),
            "socket" => assert!(file_type.is_socket(), "{name}: the socket changed type"),
            _ => assert!(file_type.is_dir(), "{name}: the directory changed type"),
        }
        assert_eq!(
            (after.dev(), after.ino()),
            (before.dev(), before.ino()),
            "{name}: the existing file was replaced"
        );
    }
    assert_eq!(
        dir.entries(),
        vec!["folder", "hello.rf", "pipe", "sock"],
        "a refused special-output build left unexpected files"
    );
    drop(listener);
}

// REQ-080, REQ-085: --help inside `reef build` is accepted after the input
// path or an option when nothing follows it; anything after it is a usage
// error (the existing checks cover the trailing-argument side).

#[test]
fn help_flag_is_accepted_after_other_build_arguments() {
    let dir = TempDir::new("cli-help-order");
    let input = copy_fixture(&dir, "hello.rf");

    let after_input = reef(&dir, &["build", &input, "--help"]);
    assert_eq!(after_input.status, 0, "stderr: {}", after_input.err());
    assert_eq!(after_input.err(), "");
    assert_eq!(after_input.out(), format!("{BUILD_USAGE}\n"));

    let after_option = reef(&dir, &["build", "-o", "prog", "--help"]);
    assert_eq!(after_option.status, 0, "stderr: {}", after_option.err());
    assert_eq!(after_option.out(), format!("{BUILD_USAGE}\n"));
    assert!(!dir.join("prog").exists(), "a help run wrote an output");

    // A usage error on the top-level command line prints the top-level
    // three-line summary; an error inside `reef build` prints the one-line
    // build usage.
    let top = reef(&dir, &["--bogus"]);
    assert_eq!(top.status, 2);
    assert_eq!(
        top.err(),
        format!("error: unknown option `--bogus`\n{TOP_USAGE}\n")
    );
    assert_eq!(top.err().lines().count(), 4);
    assert_eq!(top.out(), "");

    let inner = reef(&dir, &["build", "--bogus"]);
    assert_eq!(inner.status, 2);
    assert_eq!(
        inner.err(),
        format!("error: unknown option `--bogus`\n{BUILD_USAGE}\n")
    );
    assert_eq!(inner.err().lines().count(), 2);
    assert_eq!(inner.out(), "");
}

// REQ-081: the same-file refusal follows inodes, so a hard link or a
// symbolic link to the input is refused too; a symbolic link output that
// points elsewhere is replaced as a link without writing its target.

#[cfg(unix)]
#[test]
fn same_file_check_follows_links_and_symlink_output_is_replaced_as_a_link() {
    require_linux!();
    let dir = TempDir::new("cli-links");
    let input = copy_fixture(&dir, "hello.rf");
    let before = fs::read(dir.join(&input)).expect("read source");

    fs::hard_link(dir.join(&input), dir.join("hard.rf")).expect("create hard link");
    let run = reef(&dir, &["build", &input, "-o", "hard.rf"]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(run.err().starts_with("error: output path"), "{}", run.err());
    assert_eq!(fs::read(dir.join(&input)).expect("read source"), before);
    fs::remove_file(dir.join("hard.rf")).expect("remove hard link");

    std::os::unix::fs::symlink("hello.rf", dir.join("alias.rf")).expect("create symlink");
    let run = reef(&dir, &["build", &input, "-o", "alias.rf"]);
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(run.err().starts_with("error: output path"), "{}", run.err());
    assert_eq!(fs::read(dir.join(&input)).expect("read source"), before);
    fs::remove_file(dir.join("alias.rf")).expect("remove symlink");

    let target = dir.join("target.txt");
    fs::write(&target, b"keep").expect("write target");
    std::os::unix::fs::symlink("target.txt", dir.join("link.out")).expect("create link");
    let run = reef(&dir, &["build", &input, "-o", "link.out"]);
    assert_eq!(run.status, 0, "stderr: {}", run.err());
    let metadata = fs::symlink_metadata(dir.join("link.out")).expect("metadata");
    assert!(
        metadata.file_type().is_file(),
        "the link was not replaced by a file"
    );
    assert_eq!(fs::read(&target).expect("read target"), b"keep");
    assert_prints_hello(&dir, "link.out");
}

fn reef_build_m2_with_timeout(
    dir: &TempDir,
    input: &str,
    timeout: std::time::Duration,
) -> Option<Run> {
    use std::io::Read;
    use std::process::Stdio;
    use std::time::Instant;

    let mut child = Command::new(env!("CARGO_BIN_EXE_reef"))
        .current_dir(dir.path())
        .args(["build", input, "--edition=m2", "-o", "hang.out"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn reef build");
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = Vec::new();
                let mut stderr = Vec::new();
                if let Some(mut out) = child.stdout.take() {
                    let _ = out.read_to_end(&mut stdout);
                }
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_end(&mut stderr);
                }
                return Some(Run {
                    stdout,
                    stderr,
                    status: status.code().unwrap_or(-1),
                });
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(error) => panic!("wait reef build: {error}"),
        }
    }
}

#[test]
fn malformed_nested_result_type_argument_does_not_hang_the_compiler() {
    let dir = TempDir::new("m2-result-nested-lt-hang");
    for (index, src) in [
        "fn f() -> Result<Int<Option<Bool> { Result::Ok(1) }\nfn main() {}\n",
        "fn f() -> Result<Int<Option<Bool>, ParseError> { Result::Ok(1) }\nfn main() {}\n",
        "fn f(a: Result<Int<Option<Bool>>) -> Int { 1 }\nfn main() {}\n",
    ]
    .iter()
    .enumerate()
    {
        let name = format!("case_{index}.rf");
        write_source(&dir, &name, src);
        let run = reef_build_m2_with_timeout(&dir, &name, std::time::Duration::from_secs(10))
            .unwrap_or_else(|| panic!("reef build hung on malformed type:\n{src}"));
        assert_eq!(
            run.status,
            1,
            "malformed Result type must fail:\n{src}\nstderr:\n{}",
            run.err()
        );
        assert!(
            run.err().contains("error[E0201]"),
            "expected E0201, got:\n{}",
            run.err()
        );
        assert!(!dir.join("hang.out").exists(), "failed build left hang.out");
    }

    // Recovery stops after the outer `>` of a wrong-arity `Result`, leaving
    // `{ Result::Ok(1) }` intact for sema to report the `Result` arity error.
    let recovery_src = "fn f() -> Result<Int<Option<Int>>> { Result::Ok(1) }\nfn main() {}\n";
    write_source(&dir, "recover.rf", recovery_src);
    let run = reef_build_m2_with_timeout(&dir, "recover.rf", std::time::Duration::from_secs(10))
        .expect("parser recovery must terminate");
    assert_eq!(run.status, 1, "stderr: {}", run.err());
    assert!(run.err().contains("error[E0201]"), "{}", run.err());
    assert!(run.err().contains("Result"), "{}", run.err());
    assert!(!dir.join("hang.out").exists());
}
