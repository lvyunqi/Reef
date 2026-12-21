//! Linking of a generated object file into a native executable.
//!
//! The object file is written to a unique temporary path next to the requested
//! output and handed to the system C compiler driver `cc`, which invokes the
//! system linker. Temporary files are removed on every path, and a partially
//! written output is removed when the link fails.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// Links the object bytes into an executable at `output`.
///
/// On success the executable is in place and no temporary file remains. On
/// failure the previous contents of `output` are untouched and a partial
/// output created by the linker is removed.
pub fn link(object: &[u8], output: &str) -> Result<(), String> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let output_path = Path::new(output);
    let directory = match output_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let object_path = directory.join(format!(".reef-{pid}-{id}.o"));
    let partial_path = directory.join(format!(".reef-{pid}-{id}.out"));

    if let Err(error) = fs::write(&object_path, object) {
        let _ = fs::remove_file(&object_path);
        return Err(format!("cannot write temporary object file: {error}"));
    }

    let status = Command::new("cc")
        .arg("-o")
        .arg(&partial_path)
        .arg(&object_path)
        .output();
    let _ = fs::remove_file(&object_path);
    match status {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let _ = fs::remove_file(&partial_path);
            let detail = single_line(&String::from_utf8_lossy(&output.stderr));
            let exit = output
                .status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "signal".to_string());
            return Err(if detail.is_empty() {
                format!("linker failed (cc exited with status {exit})")
            } else {
                format!("linker failed: {detail}")
            });
        }
        Err(error) => {
            let _ = fs::remove_file(&partial_path);
            return Err(format!(
                "failed to run the system linker driver `cc`: {error}"
            ));
        }
    }

    if let Err(error) = fs::rename(&partial_path, output_path) {
        let _ = fs::remove_file(&partial_path);
        return Err(format!("cannot write output file `{output}`: {error}"));
    }
    Ok(())
}

/// Collapses a multi-line tool message into one driver-error line.
fn single_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}
