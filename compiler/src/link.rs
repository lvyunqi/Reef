//! Linking of a generated object file into a native executable.
//!
//! The object file is written to a private temporary directory next to the
//! requested output and handed to the system C compiler driver `cc`, which
//! invokes the system linker. The directory is created with an exclusive
//! `mkdir`, so no other process can pre-create its name; it is removed on
//! every path, and a partially written output is removed when the link fails.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

/// A private scratch directory next to the requested output.
struct ScratchDir {
    /// The directory path; `None` once it has been removed explicitly.
    path: Option<PathBuf>,
}

impl ScratchDir {
    /// Creates a fresh scratch directory in `directory`.
    ///
    /// `mkdir` fails when the name exists, so a name another process has
    /// taken is skipped and the next id is tried. On Unix the directory is
    /// created private to the calling user.
    /// The name the caller asked for as the output is never used for the
    /// scratch directory: a build may target a file called `.reef-...`, and
    /// claiming that name would make the final rename land on a directory.
    fn create(directory: &Path, reserved: &Path) -> Result<ScratchDir, String> {
        let reserved_name = reserved.file_name();
        loop {
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let name = format!(".reef-{}-{}", std::process::id(), id);
            if Some(name.as_str()) == reserved_name.and_then(|name| name.to_str()) {
                continue;
            }
            let path = directory.join(&name);
            match make_private_dir(&path) {
                Ok(()) => return Ok(ScratchDir { path: Some(path) }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(format!("cannot write temporary object file: {error}")),
            }
        }
    }
}

impl ScratchDir {
    /// The directory path.
    fn path(&self) -> &Path {
        self.path
            .as_deref()
            .expect("scratch directory is still present")
    }

    /// Removes the directory explicitly and reports a failure.
    ///
    /// Used before the output is committed, when a cleanup error can still
    /// fail the build without touching the previous output (REQ-081, REQ-087).
    fn remove(mut self) -> std::io::Result<()> {
        let path = self
            .path
            .take()
            .expect("scratch directory is still present");
        remove_scratch_dir(&path)
    }
}

/// Removes a scratch directory this build created, restoring the owner's
/// access bits first when a tool took them away.
///
/// A `cc` wrapper can chmod the scratch directory to a mode without write
/// or search permission before failing. The directory belongs to this build
/// (it sits in the output directory and was created exclusively by
/// [`ScratchDir::create`]), so its owner bits are restored before the
/// recursive removal is tried again. The returned error is the
/// one from the final removal attempt.
fn remove_scratch_dir(path: &Path) -> std::io::Result<()> {
    // A cc wrapper can leave a nested directory inside the scratch tree at
    // mode 0500 holding files; such a tree cannot be removed
    // by an unprivileged process even when the scratch root is writable.
    // Restore the owner access bits over the whole tree first, then remove
    // it. A missing tree is already gone.
    restore_owner_access(path);
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(metadata) = fs::symlink_metadata(path)
                    && metadata.file_type().is_dir()
                {
                    let mode = metadata.permissions().mode();
                    if mode & 0o700 != 0o700 {
                        // Restore the owner's read, write, and search bits
                        // and clear nothing else; a second attempt follows.
                        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
                        return fs::remove_dir_all(path);
                    }
                }
            }
            Err(error)
        }
    }
}

/// Restores the owner's read, write, and search bits on `path` and every
/// directory below it, for a scratch tree this build created.
///
/// A `cc` wrapper can leave a nested directory inside the scratch directory
/// without owner write permission (for example `inner` at mode 0500 holding
/// a file). The scratch directory is this build's own private directory, so
/// its owner bits are restored before removal so the leftovers can be
/// removed cleanly.
#[cfg(unix)]
fn restore_owner_access(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.file_type().is_dir() {
        return;
    }
    let mode = metadata.permissions().mode();
    if mode & 0o700 != 0o700 {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
    }
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            restore_owner_access(&entry.path());
        }
    }
}

#[cfg(not(unix))]
fn restore_owner_access(_path: &Path) {}

/// Recursively removes a directory left inside the scratch directory after
/// restoring owner access to it and its subdirectories.
fn remove_tree_with_owner_access(path: &Path) -> std::io::Result<()> {
    restore_owner_access(path);
    fs::remove_dir_all(path)
}

/// Returns the failure message for a directory entry that cannot be read
/// while cleaning the scratch directory.
///
/// An unreadable entry is a cleanup failure, not an empty directory: skipping
/// it would let the re-scan report that nothing remains and commit the output
/// over a leftover.
fn entry_read_error_message(error: &std::io::Error, during_rescan: bool) -> String {
    if during_rescan {
        format!("cannot re-read the temporary directory: {error}")
    } else {
        format!("cannot read a temporary directory entry: {error}")
    }
}

/// One item read from the scratch directory during cleanup: an entry path
/// or a read failure.
type ScratchItem = std::io::Result<PathBuf>;

/// Iterates the entries of a scratch directory.
///
/// Production wraps `std::fs::read_dir`; tests supply a scripted reader so
/// a per-entry failure in the first pass and in the re-scan is exercised
/// directly instead of through a message formatter.
trait ScratchEntries {
    fn next_entry(&mut self) -> Option<ScratchItem>;
}

/// The production reader over `std::fs::read_dir`.
struct FsEntries {
    entries: std::fs::ReadDir,
}

impl ScratchEntries for FsEntries {
    fn next_entry(&mut self) -> Option<ScratchItem> {
        self.entries
            .next()
            .map(|item| item.map(|entry| entry.path()))
    }
}

/// Opens a reader over `directory`.
fn open_scratch_entries(directory: &Path) -> std::io::Result<Box<dyn ScratchEntries>> {
    Ok(Box::new(FsEntries {
        entries: fs::read_dir(directory)?,
    }))
}

/// Lists the entries a reader yields apart from `partial_path`.
///
/// An entry that cannot be read is kept as a placeholder so the caller still
/// reports a leftover.
fn remaining_entries_from(reader: &mut dyn ScratchEntries, partial_path: &Path) -> Vec<String> {
    let mut remaining = Vec::new();
    while let Some(item) = reader.next_entry() {
        match item {
            Ok(path) => {
                if path != partial_path {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned());
                    remaining.push(name);
                }
            }
            Err(_error) => {
                remaining.push("<unreadable entry>".to_string());
                return remaining;
            }
        }
    }
    remaining
}

/// Lists the entries a scratch directory still holds apart from
/// `partial_path`.
///
/// A directory that no longer exists holds nothing, so `NotFound` is an empty
/// list. Any other failure to enumerate it is returned as an error: the
/// re-scan is the evidence that the cleanup left nothing behind, and reading
/// a failure as an empty list would commit the output over a leftover
/// An entry that cannot be read is kept as a
/// placeholder so the caller still reports a leftover. The production cleanup
/// goes through `remove_scratch_leftovers_with` with injected readers, so this
/// wrapper is kept for its direct tests.
#[cfg(test)]
fn remaining_entries(directory: &Path, partial_path: &Path) -> std::io::Result<Vec<String>> {
    let mut reader = match open_scratch_entries(directory) {
        Ok(reader) => reader,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(remaining_entries_from(reader.as_mut(), partial_path))
}

/// Removes every entry of the scratch directory other than the candidate
/// output `partial_path`, so a successful build leaves nothing behind in the
/// working directory (REQ-087).
///
/// A `cc` wrapper that reports success can still leave extra files or
/// directories beside the linked output. They are removed before the output
/// is committed; when an entry still cannot be removed, the error names it
/// and the build fails before the rename, so the previous output keeps its
/// bytes and permissions. An entry the re-scan cannot even read is the same
/// kind of failure: the re-scan is the evidence that nothing remains
/// The two readers are injected so the
/// fallible iteration can be tested without a filesystem that fails
/// mid-listing.
fn remove_scratch_leftovers(scratch: &ScratchDir, partial_path: &Path) -> Result<(), String> {
    let path = scratch.path();
    remove_scratch_leftovers_with(
        &mut || open_scratch_entries(path),
        &mut || open_scratch_entries(path),
        partial_path,
    )
}

/// The cleanup core over two injected readers: the first pass removes, the
/// second re-scans for what remains.
fn remove_scratch_leftovers_with(
    open_first: &mut dyn FnMut() -> std::io::Result<Box<dyn ScratchEntries>>,
    open_rescan: &mut dyn FnMut() -> std::io::Result<Box<dyn ScratchEntries>>,
    partial_path: &Path,
) -> Result<(), String> {
    let mut entries = match open_first() {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(format!("cannot read temporary directory: {error}")),
    };
    let mut first_error: Option<String> = None;
    while let Some(item) = entries.next_entry() {
        // A directory entry that cannot be read is a cleanup failure, not an
        // empty directory: ignoring it would let the later re-scan report
        // "nothing remains" and commit the output over a leftover.
        let path = match item {
            Ok(path) => path,
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(entry_read_error_message(&error, false));
                }
                continue;
            }
        };
        if path == partial_path {
            continue;
        }
        let is_directory = fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_dir())
            .unwrap_or(false);
        let result = if is_directory {
            remove_tree_with_owner_access(&path)
        } else {
            fs::remove_file(&path)
        };
        if let Err(error) = result
            && error.kind() != std::io::ErrorKind::NotFound
            && first_error.is_none()
        {
            first_error = Some(format!(
                "cannot remove temporary file `{}`: {error}",
                crate::diag::escape_text(&path.to_string_lossy())
            ));
        }
    }
    // The re-scan is the evidence that nothing was left behind.
    let mut remaining = match open_rescan() {
        Ok(mut reader) => remaining_entries_from(reader.as_mut(), partial_path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            if first_error.is_none() {
                first_error = Some(entry_read_error_message(&error, true));
            }
            Vec::new()
        }
    };
    if remaining.is_empty() {
        if let Some(message) = first_error {
            return Err(message);
        }
        return Ok(());
    }
    remaining.sort();
    // A re-scanned name can contain a line break or a backslash; escape
    // each name like the removal message does, so REQ-077 still reports
    // one driver-error line.
    let remaining_text = remaining
        .iter()
        .map(|name| crate::diag::escape_text(name))
        .collect::<Vec<_>>()
        .join("`, `");
    // An earlier entry error must not hide a name the re-scan still saw: both
    // are reported on the same line so the driver error names what remains.
    if let Some(message) = first_error {
        return Err(format!(
            "{message}; temporary directory still contains `{remaining_text}` after cleanup"
        ));
    }
    Err(format!(
        "temporary directory still contains `{remaining_text}` after cleanup"
    ))
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = remove_scratch_dir(&path);
        }
    }
}

/// Creates a directory that no other user can enter or alter.
///
/// A directory's mode is filtered by the process umask: a umask such as 0100
/// would strip the owner's search bit from the 0700 request and make the
/// directory unusable. Read the mode after creation and chmod to 0700 only
/// when the umask has stripped an owner bit: a chmod clears the setgid bit
/// the kernel copied from a setgid parent directory for a caller outside
/// its group, so an already-correct mode is left alone. If reading or
/// setting the mode fails, remove the directory again so a failed build
/// leaves nothing behind.
#[cfg(unix)]
fn make_private_dir(path: &Path) -> std::io::Result<()> {
    use std::fs::DirBuilder;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    DirBuilder::new().mode(0o700).create(path)?;
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            let _ = fs::remove_dir(path);
            return Err(error);
        }
    };
    let mode = metadata.permissions().mode() & 0o7777;
    if mode & 0o700 == 0o700 {
        return Ok(());
    }
    let result = fs::set_permissions(
        path,
        std::fs::Permissions::from_mode(0o700 | (mode & 0o2000)),
    );
    if let Err(error) = result {
        let _ = fs::remove_dir(path);
        return Err(error);
    }
    Ok(())
}

/// Creates a directory that no other process can enter or alter.
#[cfg(not(unix))]
fn make_private_dir(path: &Path) -> std::io::Result<()> {
    fs::create_dir(path)
}

/// Links the object bytes into an executable at `output`.
///
/// On success the executable is in place and no temporary file remains. On
/// failure the previous contents of `output` are untouched and a partial
/// output created by the linker is removed.
pub fn link(object: &[u8], output: &str) -> Result<(), String> {
    let output_path = Path::new(output);
    let directory = match output_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let scratch = ScratchDir::create(&directory, output_path)?;
    let object_path = scratch.path().join("object.o");
    let partial_path = scratch.path().join("output");
    write_object_file(&scratch, &object_path, &partial_path, object)?;
    // A `cc` wrapper could make the partial output a hard link to the old
    // output (or another existing file), so a later chmod would change that
    // file's mode even when the build fails before the rename. Remember the
    // old output's identity so a shared inode is refused before any
    // permission change.
    let previous_identity = file_identity(output_path);
    run_linker(&scratch, &directory, &object_path, &partial_path)?;
    verify_partial_output(&scratch, &object_path, &partial_path, previous_identity)?;
    set_output_executable(&scratch, &object_path, &partial_path)?;
    commit_output(output_path, output, &scratch, &object_path, &partial_path)?;
    let _ = scratch.remove();
    Ok(())
}

/// Writes `object` into the scratch object file, with the unix mode set to
/// 0600 on the open handle before the linker reads it.
///
/// The file's initial mode is filtered by the umask: a umask such as 0400
/// would leave the owner without read access, and `cc` (which reopens the
/// object by path) could not read it. Setting 0600 on the open handle
/// (chmod is not subject to the umask) before handing it to the linker fixes
/// that.
fn write_object_file(
    scratch: &ScratchDir,
    object_path: &Path,
    partial_path: &Path,
    object: &[u8],
) -> Result<(), String> {
    let mut object_file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(object_path)
    {
        Ok(file) => file,
        Err(error) => {
            let message = format!("cannot write temporary object file: {error}");
            return Err(with_cleanup_failure(
                message,
                cleanup(scratch, object_path, partial_path),
            ));
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) = object_file.set_permissions(fs::Permissions::from_mode(0o600)) {
            // Close the handle before cleanup so the file can be removed on
            // every platform, and report a failed cleanup on the same line.
            drop(object_file);
            let message = format!("cannot write temporary object file: {error}");
            return Err(with_cleanup_failure(
                message,
                cleanup(scratch, object_path, partial_path),
            ));
        }
    }
    if let Err(error) = object_file.write_all(object) {
        drop(object_file);
        let message = format!("cannot write temporary object file: {error}");
        return Err(with_cleanup_failure(
            message,
            cleanup(scratch, object_path, partial_path),
        ));
    }
    drop(object_file);
    Ok(())
}

/// Runs the system linker driver `cc` on the object file into the partial
/// output, escaping the known paths of its stderr text.
fn run_linker(
    scratch: &ScratchDir,
    directory: &Path,
    object_path: &Path,
    partial_path: &Path,
) -> Result<(), String> {
    let status = Command::new("cc")
        .arg("-o")
        .arg(partial_path)
        .arg(object_path)
        .output();
    match status {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            // cc may quote the temporary output path, the object path, or
            // their directory in its stderr; escape every known path once
            // before the message is collapsed to one line (REQ-090).
            let stderr_text = String::from_utf8_lossy(&output.stderr);
            // The known paths are the ones this build created for cc: the
            // partial output, the object file, their scratch directory, and
            // the output directory itself (a tool may quote the directory
            // that holds the scratch directory). A path without a backslash,
            // line feed, or carriage return escapes to itself, so including
            // the output directory cannot corrupt unrelated text.
            let scratch_dir = scratch.path();
            let known: [&Path; 4] = [partial_path, object_path, scratch_dir, directory];
            let escaped = escape_paths(&stderr_text, &known);
            let detail = single_line(&escaped);
            let exit = output
                .status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "signal".to_string());
            let message = if detail.is_empty() {
                format!("linker failed (cc exited with status {exit})")
            } else {
                format!("linker failed: {detail}")
            };
            Err(with_cleanup_failure(
                message,
                cleanup(scratch, object_path, partial_path),
            ))
        }
        Err(error) => {
            let message = format!("failed to run the system linker driver `cc`: {error}");
            Err(with_cleanup_failure(
                message,
                cleanup(scratch, object_path, partial_path),
            ))
        }
    }
}

/// Checks that the partial output the linker left is a file this build
/// created and a valid Linux x86-64 ELF executable, before any permission
/// change or rename.
fn verify_partial_output(
    scratch: &ScratchDir,
    object_path: &Path,
    partial_path: &Path,
    previous_identity: Option<(u64, u64)>,
) -> Result<(), String> {
    // The partial output must not be the same file as the previous output:
    // it is still in the scratch directory, so sharing its inode means the
    // linker hard-linked it. Check this before anything reads or changes the
    // partial output's metadata: check_linked adds the owner read bit to a
    // 0200 file, and that chmod would alter the old output's mode even when
    // the build then fails.
    if let Some(identity) = previous_identity
        && file_identity(partial_path) == Some(identity)
    {
        return Err(with_cleanup_failure(
            "linker failed: the output file aliases the previous output file".to_string(),
            cleanup(scratch, object_path, partial_path),
        ));
    }
    // The partial output must be a file this build created: a hard link made
    // by a cc wrapper has more than one name, and any chmod on it would
    // change the other name too.
    #[cfg(unix)]
    if let Ok(metadata) = fs::symlink_metadata(partial_path)
        && metadata.file_type().is_file()
        && {
            use std::os::unix::fs::MetadataExt;
            metadata.nlink() > 1
        }
    {
        return Err(with_cleanup_failure(
            "linker failed: the output file is a hard link to another file".to_string(),
            cleanup(scratch, object_path, partial_path),
        ));
    }
    // A linker that exits 0 without leaving a usable executable must not
    // replace the previous output. Require a non-empty regular file with the
    // Linux x86-64 ELF header before the permission change and the rename.
    // This only rules out an obviously wrong result; it cannot prove that
    // the file runs (REQ-084 keeps Reef from executing it).
    if let Err(message) = check_linked(partial_path) {
        return Err(with_cleanup_failure(
            format!("linker failed: {message}"),
            cleanup(scratch, object_path, partial_path),
        ));
    }
    Ok(())
}

/// Sets the owner execute bit on the partial output on Unix.
///
/// A restrictive umask can strip the owner execute bit cc gave the partial
/// output; REQ-087 requires the executable bit, so set it on the partial path
/// before the rename — the rename is the final commit step, and a failure
/// before it leaves the old output untouched (REQ-081).
#[cfg(unix)]
fn set_output_executable(
    scratch: &ScratchDir,
    object_path: &Path,
    partial_path: &Path,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(partial_path) {
        Ok(metadata) => {
            let mut permissions = metadata.permissions();
            permissions.set_mode(permissions.mode() | 0o100);
            if let Err(error) = fs::set_permissions(partial_path, permissions) {
                let message = format!("cannot set the output file permission: {error}");
                return Err(with_cleanup_failure(
                    message,
                    cleanup(scratch, object_path, partial_path),
                ));
            }
        }
        Err(error) => {
            let message = format!("cannot read the output file metadata: {error}");
            return Err(with_cleanup_failure(
                message,
                cleanup(scratch, object_path, partial_path),
            ));
        }
    }
    Ok(())
}

/// The no-op counterpart of `set_output_executable()` on platforms without
/// unix permission bits.
#[cfg(not(unix))]
fn set_output_executable(
    _scratch: &ScratchDir,
    _object_path: &Path,
    _partial_path: &Path,
) -> Result<(), String> {
    Ok(())
}

/// Checks that the output path is replaceable, removes the intermediate
/// object file and commits the partial output over the old one.
fn commit_output(
    output_path: &Path,
    output: &str,
    scratch: &ScratchDir,
    object_path: &Path,
    partial_path: &Path,
) -> Result<(), String> {
    if let Err(message) = check_replaceable(output_path) {
        let message = format!(
            "cannot write output file `{}`: {message}",
            crate::diag::escape_text(output)
        );
        return Err(with_cleanup_failure(
            message,
            cleanup(scratch, object_path, partial_path),
        ));
    }
    // Remove the intermediate object file explicitly before the output is
    // committed, so a cleanup failure can still fail the build without
    // touching the previous output (REQ-081, REQ-087); the empty directory
    // left by this removal is removed again by the explicit directory
    // removal below.
    if let Err(error) = fs::remove_file(object_path) {
        let message = format!("cannot remove temporary object file: {error}");
        return Err(with_cleanup_failure(
            message,
            cleanup(scratch, object_path, partial_path),
        ));
    }
    if let Err(message) = commit_output_with(output_path, output, partial_path, &mut || {
        remove_scratch_leftovers(scratch, partial_path)
    }) {
        return Err(with_cleanup_failure(
            message,
            cleanup(scratch, object_path, partial_path),
        ));
    }
    Ok(())
}

/// Removes the scratch leftovers and commits the candidate output by renaming
/// it over `output_path`.
///
/// The leftover cleanup runs before the rename, so a leftover that survives
/// or an entry the re-scan cannot read fails the build while the previous
/// output is still untouched (REQ-081, REQ-087). The cleanup
/// step is a parameter so a test can inject a reader failure after the
/// object file has been removed and observe that the rename never happens.
fn commit_output_with(
    output_path: &Path,
    output: &str,
    partial_path: &Path,
    remove_leftovers: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    // A cc wrapper can leave extra files or directories in the scratch
    // directory beside the candidate output. A successful build leaves no
    // other files in the working directory (REQ-087), so remove them before
    // the output is committed; if anything still remains, fail before the
    // rename so the previous output is untouched and the error names the
    // leftover.
    remove_leftovers()?;
    // From here on the rename is the final commit step. If the scratch
    // directory cannot be removed afterwards, the new output is already in
    // place and the build still succeeds: the failure is limited to the
    // temporary directory, which REQ-087 reports as a best-effort cleanup
    // after a successful build.
    if let Err(error) = fs::rename(partial_path, output_path) {
        return Err(format!(
            "cannot write output file `{}`: {error}",
            crate::diag::escape_text(output)
        ));
    }
    Ok(())
}

/// Removes the scratch files of a failed link and returns the first error
/// that prevented it, if any.
///
/// A failed link must not leave the intermediate object or a partial output
/// behind (REQ-087). The directory is this build's own exclusive scratch
/// directory, so its owner access bits are restored before the removal is
/// tried again when a tool changed them. On success the
/// directory is gone and `None` is returned; otherwise the error describes
/// what remains.
fn cleanup(scratch: &ScratchDir, object_path: &Path, partial_path: &Path) -> Option<String> {
    // Restore the scratch directory's owner access bits first when a tool
    // took them away: without write or search permission the files inside
    // cannot be removed either, and a successful restore must not leave a
    // stale error behind.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = fs::symlink_metadata(scratch.path())
            && metadata.file_type().is_dir()
        {
            let mode = metadata.permissions().mode();
            if mode & 0o700 != 0o700 {
                let _ =
                    fs::set_permissions(scratch.path(), fs::Permissions::from_mode(mode | 0o700));
            }
        }
    }
    // Remove the partial output and the object explicitly first, so the
    // error names the file that could not be removed; then remove the
    // directory itself, restoring its owner bits when needed.
    let mut first_error: Option<(PathBuf, String)> = None;
    for path in [partial_path, object_path] {
        // A cc wrapper can leave a directory at the partial output path; a
        // directory is removed recursively, while a symlink or a regular
        // file is removed as a single directory entry so a link's target is
        // never touched.
        let is_directory = fs::symlink_metadata(path)
            .map(|metadata| metadata.file_type().is_dir())
            .unwrap_or(false);
        let result = if is_directory {
            // A failed cc wrapper can leave a nested directory at mode 0500
            // holding files; restore the owner access bits over the tree
            // before removing it, as the success path already does.
            restore_owner_access(path);
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        };
        match result {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some((
                        path.to_path_buf(),
                        format!(
                            "cannot remove temporary file `{}`: {error}",
                            crate::diag::escape_text(&path.to_string_lossy())
                        ),
                    ));
                }
            }
        }
    }
    finish_cleanup(scratch, first_error)
}

/// Removes the scratch directory after the explicit file removals and turns
/// the result into the cleanup error, if anything remains.
///
/// Removing one file can fail transiently (a tool may still hold it open)
/// while the recursive removal of the whole directory succeeds afterwards.
/// When the directory is gone nothing remains, so an earlier file error is
/// dropped instead of naming a path that no longer exists; when the
/// directory persists, the error names the file that is still there, or the
/// directory itself.
fn finish_cleanup(scratch: &ScratchDir, file_error: Option<(PathBuf, String)>) -> Option<String> {
    match remove_scratch_dir(scratch.path()) {
        Ok(()) => None,
        Err(error) => {
            if let Some((path, message)) = file_error
                && fs::symlink_metadata(&path).is_ok()
            {
                return Some(message);
            }
            Some(format!(
                "cannot remove temporary directory `{}`: {error}",
                crate::diag::escape_text(&scratch.path().to_string_lossy())
            ))
        }
    }
}

/// Appends the cleanup failure, if any, to a link failure message so the
/// driver error names the files that remain.
fn with_cleanup_failure(message: String, cleanup_error: Option<String>) -> String {
    match cleanup_error {
        Some(error) => format!("{message}; {error}"),
        None => message,
    }
}

/// The identity of a file on Unix: its device and inode numbers, used to
/// detect two paths that name the same file (REQ-081). `None` on other
/// platforms or when the path does not exist.
#[cfg(unix)]
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

#[cfg(not(unix))]
fn file_identity(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// The size of an `Elf64_Ehdr`, the ELF64 file header.
const ELF64_HEADER_SIZE: usize = 64;
/// The size of an `Elf64_Phdr`, one ELF64 program header.
const ELF64_PROGRAM_HEADER_SIZE: usize = 56;
/// `ET_EXEC`: a non-PIE executable.
const ET_EXEC: u16 = 2;
/// `ET_DYN`: a position-independent executable (PIE) or shared object.
const ET_DYN: u16 = 3;
/// `PT_LOAD`: a loadable segment.
const PT_LOAD: u32 = 1;
/// `PT_INTERP`: the dynamic loader path that Linux reads from the file.
const PT_INTERP: u32 = 3;
/// `PF_X`: the segment is executable.
const PF_X: u32 = 1;
/// The largest program header table Linux accepts, in bytes: the loader
/// refuses a table longer than 65536 bytes (both Linux 6.12 and 6.18 keep
/// the check).
const MAX_PROGRAM_HEADER_TABLE_SIZE: u64 = 65536;
/// The largest `PT_INTERP` segment Linux accepts, in bytes: the path is read
/// into a `PATH_MAX` buffer, and a segment shorter than 2 bytes has no room
/// for a path and its NUL terminator.
const MAX_INTERPRETER_SIZE: u64 = 4096;

/// Checks that the linker output is a usable Linux x86-64 ELF executable.
///
/// The file must be a non-empty regular file, begin with the ELF magic and a
/// valid 64-bit little-endian header for the x86-64 machine, carry a program
/// header table within the file, have at least one loadable segment that has
/// file content, and map the entry point inside an executable loadable
/// segment. A `PT_INTERP` path must be between 2 and 4096 bytes long, start
/// with a non-NUL byte, and end with the NUL terminator (the loader rejects
/// a trailing byte after the terminator or a segment longer than
/// `PATH_MAX`). A 20-byte prefix, a truncated header, a relocatable
/// `ET_REL` object, or a file whose segments point past its end is rejected
/// and reported as a link failure. Returns a plain message on failure.
fn check_linked(partial: &Path) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(partial) {
        Ok(metadata) => metadata,
        Err(error) => {
            return Err(format!(
                "the linker reported success but produced no output file: {error}"
            ));
        }
    };
    if !metadata.file_type().is_file() {
        return Err("the linker reported success but the output is not a regular file".to_string());
    }
    if metadata.len() == 0 {
        return Err("the linker reported success but produced an empty file".to_string());
    }
    let file_len = metadata.len();
    let mut file = open_linked_output(partial, &metadata)?;

    // Check the four magic bytes first, so a short file that is not an ELF
    // file at all is reported as such rather than as a truncated header.
    let magic = read_at(&mut file, 0, 4)
        .map_err(|error| format!("cannot read the linked output header: {error}"))?;
    if &magic[..] != b"\x7fELF" {
        return Err("the linker output is not an ELF file".to_string());
    }
    let header = read_at(&mut file, 0, ELF64_HEADER_SIZE)
        .map_err(|error| format!("cannot read the linked output header: {error}"))?;
    let counts = check_elf_header(&header, file_len)?;
    let table = read_at(&mut file, counts.table_offset, counts.table_len)
        .map_err(|error| format!("cannot read the linked output program headers: {error}"))?;
    let mut seen = SegmentSeen::default();
    for index in 0..counts.entries as usize {
        let entry =
            &table[index * ELF64_PROGRAM_HEADER_SIZE..(index + 1) * ELF64_PROGRAM_HEADER_SIZE];
        check_program_header(&mut file, entry, counts.entry, file_len, &mut seen)?;
    }
    if !seen.has_loadable_segment {
        return Err("the linker output has no loadable segment".to_string());
    }
    if !seen.entry_is_mapped {
        return Err(
            "the linker output entry point is not in an executable loadable segment".to_string(),
        );
    }
    Ok(())
}

/// Opens the linked output for reading, adding the owner read bit once on
/// Unix when a restrictive umask stripped it.
fn open_linked_output(partial: &Path, metadata: &fs::Metadata) -> Result<fs::File, String> {
    match fs::File::open(partial) {
        Ok(file) => Ok(file),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            // A restrictive umask (for example 0400) strips the owner read
            // bit from the file cc created, so the header cannot be read
            // here even though the file exists. The file is our own scratch
            // output, so add the owner read bit and try again; it is
            // removed when the build fails validation.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mut permissions = metadata.permissions();
                permissions.set_mode(permissions.mode() | 0o400);
                if let Err(error) = fs::set_permissions(partial, permissions) {
                    return Err(format!("cannot read the linked output: {error}"));
                }
                match fs::File::open(partial) {
                    Ok(file) => Ok(file),
                    Err(error) => Err(format!("cannot read the linked output: {error}")),
                }
            }
            #[cfg(not(unix))]
            {
                let _ = metadata;
                Err(format!("cannot read the linked output: {error}"))
            }
        }
        Err(error) => Err(format!("cannot read the linked output: {error}")),
    }
}

/// The parsed program header table location and entry point from a checked
/// ELF header.
struct ElfLayout {
    entry: u64,
    table_offset: u64,
    table_len: usize,
    entries: u16,
}

/// Validates the 64-bit little-endian x86-64 ELF header and returns the
/// program header table's location and the entry point.
fn check_elf_header(header: &[u8], file_len: u64) -> Result<ElfLayout, String> {
    // ELF identification: 0x7f 'E' 'L' 'F', class 2 (64-bit), data 1
    // (little-endian), ident version 1.
    if header[4] != 2 || header[5] != 1 || header[6] != 1 {
        return Err("the linker output is not a 64-bit little-endian ELF file".to_string());
    }
    let e_type = u16::from_le_bytes([header[16], header[17]]);
    let e_machine = u16::from_le_bytes([header[18], header[19]]);
    let e_version = u32::from_le_bytes([header[20], header[21], header[22], header[23]]);
    let e_entry = u64::from_le_bytes(header[24..32].try_into().expect("8 bytes"));
    let e_phoff = u64::from_le_bytes(header[32..40].try_into().expect("8 bytes"));
    let e_ehsize = u16::from_le_bytes([header[52], header[53]]);
    let e_phentsize = u16::from_le_bytes([header[54], header[55]]);
    let e_phnum = u16::from_le_bytes([header[56], header[57]]);
    if e_machine != 0x3e {
        return Err("the linker output is not an x86-64 ELF file".to_string());
    }
    if e_version != 1 || e_ehsize as usize != ELF64_HEADER_SIZE {
        return Err("the linker output has an invalid ELF header".to_string());
    }
    if e_type != ET_EXEC && e_type != ET_DYN {
        return Err("the linker output is not an executable ELF file".to_string());
    }
    if e_phentsize as usize != ELF64_PROGRAM_HEADER_SIZE || e_phnum == 0 {
        return Err("the linker output has no program header table".to_string());
    }
    let table_len = (e_phnum as u64)
        .checked_mul(e_phentsize as u64)
        .ok_or_else(|| "the linker output has an invalid program header table".to_string())?;
    let table_end = e_phoff
        .checked_add(table_len)
        .ok_or_else(|| "the linker output has an invalid program header table".to_string())?;
    if e_phoff < ELF64_HEADER_SIZE as u64 || table_end > file_len {
        return Err("the linker output has an invalid program header table".to_string());
    }
    if table_len > MAX_PROGRAM_HEADER_TABLE_SIZE {
        return Err("the linker output has a program header table that is too large".to_string());
    }
    Ok(ElfLayout {
        entry: e_entry,
        table_offset: e_phoff,
        table_len: table_len as usize,
        entries: e_phnum,
    })
}

/// Whether a program header loop has seen a loadable segment with content
/// and an entry point inside an executable loadable segment.
#[derive(Default)]
struct SegmentSeen {
    has_loadable_segment: bool,
    entry_is_mapped: bool,
}

/// Validates one ELF program header and updates the seen flags.
fn check_program_header(
    file: &mut fs::File,
    entry: &[u8],
    e_entry: u64,
    file_len: u64,
    seen: &mut SegmentSeen,
) -> Result<(), String> {
    let p_type = u32::from_le_bytes(entry[0..4].try_into().expect("4 bytes"));
    let p_flags = u32::from_le_bytes(entry[4..8].try_into().expect("4 bytes"));
    let p_offset = u64::from_le_bytes(entry[8..16].try_into().expect("8 bytes"));
    let p_vaddr = u64::from_le_bytes(entry[16..24].try_into().expect("8 bytes"));
    let p_filesz = u64::from_le_bytes(entry[32..40].try_into().expect("8 bytes"));
    let p_memsz = u64::from_le_bytes(entry[40..48].try_into().expect("8 bytes"));
    // Every segment that has bytes in the file must have them inside the
    // file: the loader reads them, so a `PT_INTERP` path (or any other
    // content segment) that starts at or past the end of the file is a
    // broken executable even if its header fields look consistent. The
    // addition is checked, so an overflowing offset and size is refused.
    if p_filesz > 0 {
        let inside = p_offset
            .checked_add(p_filesz)
            .is_some_and(|end| end <= file_len);
        if !inside {
            return Err("the linker output has a segment outside the file".to_string());
        }
    }
    match p_type {
        PT_LOAD => check_loadable_segment(p_flags, p_vaddr, p_filesz, p_memsz, e_entry, seen),
        PT_INTERP => check_interpreter_segment(file, p_offset, p_filesz),
        _ => Ok(()),
    }
}

/// Validates a `PT_LOAD` segment and records whether it has content and maps
/// the entry point.
fn check_loadable_segment(
    p_flags: u32,
    p_vaddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    e_entry: u64,
    seen: &mut SegmentSeen,
) -> Result<(), String> {
    if p_filesz > 0 && p_filesz > p_memsz {
        return Err("the linker output has an invalid loadable segment".to_string());
    }
    if p_filesz > 0 {
        // The entry point must lie inside an executable loadable
        // segment that has file content. Without this,
        // a file whose header has an entry of 0 (or one outside every
        // mapped range) would be accepted even though the kernel
        // cannot start it.
        if p_flags & PF_X != 0 {
            // The address range must not wrap around the 64-bit address space:
            // a wrapping sum is below `p_vaddr`, so it can never contain the
            // entry point, and reporting the overflow separately keeps the
            // checked addition observable instead of collapsing into the
            // missing-entry error.
            let Some(end) = p_vaddr.checked_add(p_memsz) else {
                return Err(
                    "the linker output has an executable loadable segment whose address range overflows"
                        .to_string(),
                );
            };
            if e_entry >= p_vaddr && e_entry < end {
                seen.entry_is_mapped = true;
            }
        }
        seen.has_loadable_segment = true;
    }
    Ok(())
}

/// Validates a `PT_INTERP` segment: its size is checked before its bytes are
/// read, so a huge segment cannot allocate a huge buffer here.
fn check_interpreter_segment(
    file: &mut fs::File,
    p_offset: u64,
    p_filesz: u64,
) -> Result<(), String> {
    // A dynamic loader path must be non-empty and end with a NUL
    // byte. The kernel
    // reads the segment into a `PATH_MAX` buffer, requires its
    // length to be between 2 and 4096 bytes, and requires its
    // last byte to be the NUL terminator; it uses the path up to
    // the first NUL, so bytes between the first and last may be
    // anything (zero padding and bytes after an earlier NUL are
    // accepted). An empty segment, an oversized segment, a path
    // starting with NUL, or a segment whose last byte is not NUL
    // cannot name a loader. The size is checked before the bytes
    // are read, so a huge segment cannot allocate a huge buffer
    // here.
    if p_filesz == 0 {
        return Err("the linker output has an empty interpreter segment".to_string());
    }
    if !(2..=MAX_INTERPRETER_SIZE).contains(&p_filesz) {
        return Err("the linker output has an invalid interpreter segment".to_string());
    }
    let path_len = p_filesz as usize;
    let bytes = read_at(file, p_offset, path_len)
        .map_err(|error| format!("cannot read the linked output: {error}"))?;
    if bytes[0] == 0 {
        return Err("the linker output has an empty interpreter path".to_string());
    }
    if bytes[path_len - 1] != 0 {
        // The last byte must be the NUL terminator. A segment
        // with no NUL at all is unterminated; one with a NUL
        // followed by more bytes has trailing garbage after the
        // terminator that Linux rejects.
        let message = if bytes.contains(&0) {
            "the linker output has an interpreter path with bytes after its terminator"
        } else {
            "the linker output has an unterminated interpreter path"
        };
        return Err(message.to_string());
    }
    Ok(())
}

/// Reads exactly `len` bytes at `offset`, returning the buffer or the error
/// that prevented the read (including a short file). Interrupted reads are
/// retried.
fn read_at(file: &mut fs::File, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; len];
    let mut filled = 0;
    while filled < len {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "file is shorter than its ELF header claims",
                ));
            }
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(buffer)
}

/// Refuses to replace an existing file that is not a regular file or a
/// symbolic link to one.
///
/// `rename` would silently replace a FIFO, a Unix socket or a device node
/// with the executable, destroying it.
fn check_replaceable(output: &Path) -> Result<(), String> {
    match fs::symlink_metadata(output) {
        Ok(metadata) if !metadata.file_type().is_file() && !metadata.file_type().is_symlink() => {
            Err("the output path exists and is not a regular file".to_string())
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Replaces every occurrence of a known path in `text` with its text-escaped
/// form (REQ-090), so a path a tool quotes cannot add lines to a driver
/// error.
///
/// The text is scanned once, left to right, and at each position the longest
/// known path that starts there is consumed and written in its escaped form.
/// An escaped path is never scanned again, so a path whose own name contains
/// a backslash (or a shorter known path that is a suffix of a longer one)
/// cannot be escaped twice. Characters that do not start a
/// known path are copied unchanged.
fn escape_paths(text: &str, paths: &[&Path]) -> String {
    let mut entries: Vec<(String, String)> = Vec::new();
    for path in paths {
        let raw = path.to_string_lossy().into_owned();
        if raw.is_empty() {
            continue;
        }
        let escaped = crate::diag::escape_text(&raw);
        entries.push((raw, escaped));
    }
    // Longest first, so the match at a position is the longest known path.
    entries.sort_by_key(|(raw, _)| std::cmp::Reverse(raw.len()));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        if let Some((raw, escaped)) = entries
            .iter()
            .find(|(raw, _)| rest.starts_with(raw.as_str()))
        {
            out.push_str(escaped);
            rest = &rest[raw.len()..];
        } else {
            let ch = rest.chars().next().expect("non-empty rest has a char");
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    out
}

/// Collapses a multi-line tool message into one driver-error line.
///
/// Line content is kept as the tool wrote it, apart from a trailing carriage
/// return from CRLF output: a path at the start of a line may legitimately
/// begin with a space or tab (REQ-090 escapes only backslash, line feed, and
/// carriage return), and trimming would change it. Blank lines are dropped.
fn single_line(text: &str) -> String {
    text.lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
#[path = "link/tests.rs"]
mod tests;
