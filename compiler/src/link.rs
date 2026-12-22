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
        fs::remove_dir_all(path)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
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

    let mut object_file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&object_path)
    {
        Ok(file) => file,
        Err(error) => return Err(format!("cannot write temporary object file: {error}")),
    };
    // The file's initial mode is filtered by the umask: a umask such as 0400
    // would leave the owner without read access, and `cc` (which reopens
    // the object by path) could not read it. Set 0600 on the open handle
    // (chmod is not subject to the umask) before handing it to the linker.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) = object_file.set_permissions(fs::Permissions::from_mode(0o600)) {
            return Err(format!("cannot write temporary object file: {error}"));
        }
    }
    if let Err(error) = object_file.write_all(object) {
        return Err(format!("cannot write temporary object file: {error}"));
    }
    drop(object_file);

    let status = Command::new("cc")
        .arg("-o")
        .arg(&partial_path)
        .arg(&object_path)
        .output();
    match status {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            // cc may quote the temporary output path or the object path in
            // its stderr; escape those occurrences before the message is
            // collapsed to one line (REQ-090).
            let stderr_text = String::from_utf8_lossy(&output.stderr);
            let escaped = escape_paths(&stderr_text, &[&partial_path, &object_path]);
            let detail = single_line(&escaped);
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
            return Err(format!(
                "failed to run the system linker driver `cc`: {error}"
            ));
        }
    }

    // A linker that exits 0 without leaving a usable executable must not
    // replace the previous output. Require a non-empty regular file with the
    // Linux x86-64 ELF header before the permission change and the rename.
    // This only rules out an obviously wrong result; it cannot prove that
    // the file runs (REQ-084 keeps Reef from executing it).
    if let Err(message) = check_linked(&partial_path) {
        return Err(format!("linker failed: {message}"));
    }

    // A restrictive umask can strip the owner execute bit cc gave the
    // partial output; REQ-087 requires the executable bit, so set it on the
    // partial path before the rename — the rename is the final commit step,
    // and a failure before it leaves the old output untouched (REQ-081).
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        match fs::metadata(&partial_path) {
            Ok(metadata) => {
                let mut permissions = metadata.permissions();
                permissions.set_mode(permissions.mode() | 0o100);
                if let Err(error) = fs::set_permissions(&partial_path, permissions) {
                    return Err(format!("cannot set the output file permission: {error}"));
                }
            }
            Err(error) => {
                return Err(format!("cannot read the output file metadata: {error}"));
            }
        }
    }
    if let Err(message) = check_replaceable(output_path) {
        return Err(format!(
            "cannot write output file `{}`: {message}",
            crate::diag::escape_text(output)
        ));
    }
    // Remove the intermediate object file explicitly before the output is
    // committed, so a cleanup failure can still fail the build without
    // touching the previous output (REQ-081, REQ-087); the empty directory
    // left by this removal is removed again by the explicit directory
    // removal below.
    if let Err(error) = fs::remove_file(&object_path) {
        return Err(format!("cannot remove temporary object file: {error}"));
    }
    // From here on the rename is the final commit step. If the scratch
    // directory cannot be removed afterwards, the new output is already in
    // place and the build still succeeds: the failure is limited to the
    // temporary directory, which REQ-087 reports as a best-effort cleanup
    // after a successful build.
    if let Err(error) = fs::rename(&partial_path, output_path) {
        return Err(format!(
            "cannot write output file `{}`: {error}",
            crate::diag::escape_text(output)
        ));
    }
    let _ = scratch.remove();
    Ok(())
}

/// Checks that the linker's output is a non-empty regular file with the
/// Linux x86-64 ELF header (`\x7fELF`, 64-bit, little-endian, `e_machine`
/// x86-64), so an obviously failed or empty product never replaces the old
/// output. Returns a plain message on failure.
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
    let mut header = [0u8; 20];
    let mut file = match fs::File::open(partial) {
        Ok(file) => file,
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
                    Ok(file) => file,
                    Err(error) => {
                        return Err(format!("cannot read the linked output: {error}"));
                    }
                }
            }
            #[cfg(not(unix))]
            {
                return Err(format!("cannot read the linked output: {error}"));
            }
        }
        Err(error) => return Err(format!("cannot read the linked output: {error}")),
    };
    let mut filled = 0;
    while filled < header.len() {
        match file.read(&mut header[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(format!("cannot read the linked output header: {error}")),
        }
    }
    // ELF identification: 0x7f 'E' 'L' 'F', class 2 (64-bit), data 1
    // (little-endian), version 1. `e_machine` sits at offset 18 and is
    // 0x3e for x86-64.
    if filled < 4 || &header[0..4] != b"\x7fELF" {
        return Err("the linker output is not an ELF file".to_string());
    }
    if filled < header.len() {
        return Err("the linker output is too short to be an ELF header".to_string());
    }
    if header[4] != 2 || header[5] != 1 {
        return Err("the linker output is not a 64-bit little-endian ELF file".to_string());
    }
    if u16::from_le_bytes([header[18], header[19]]) != 0x3e {
        return Err("the linker output is not an x86-64 ELF file".to_string());
    }
    Ok(())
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
fn escape_paths(text: &str, paths: &[&Path]) -> String {
    let mut out = text.to_string();
    for path in paths {
        let raw = path.to_string_lossy();
        if !raw.is_empty() {
            out = out.replace(raw.as_ref(), &crate::diag::escape_text(&raw));
        }
    }
    out
}

/// Collapses a multi-line tool message into one driver-error line.
fn single_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory under the system temp directory for one test.
    fn test_base(tag: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("reef-link-test-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("create test directory");
        base
    }

    #[test]
    fn scratch_directory_is_private_and_removed_on_drop() {
        let base = test_base("private");
        let scratch =
            ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
        assert!(scratch.path().is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(scratch.path())
                .expect("scratch metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o700, "scratch directory is not private");
        }
        let path = scratch.path().to_path_buf();
        drop(scratch);
        assert!(!path.exists(), "scratch directory was not removed");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn private_directory_keeps_an_inherited_setgid_bit() {
        use std::os::unix::fs::PermissionsExt;
        let base = test_base("setgid");
        fs::set_permissions(&base, fs::Permissions::from_mode(0o2777)).expect("set setgid on base");
        // Verify the filesystem really propagates setgid through a plain
        // child directory first; some mount options and ACL setups do not.
        let probe = base.join("probe");
        fs::create_dir(&probe).expect("create probe directory");
        let probe_mode = fs::metadata(&probe)
            .expect("probe metadata")
            .permissions()
            .mode();
        let _ = fs::remove_dir_all(&probe);
        if probe_mode & 0o2000 == 0 {
            eprintln!("skipping: this filesystem does not propagate setgid");
            let _ = fs::remove_dir_all(&base);
            return;
        }
        let scratch =
            ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
        let mode = fs::metadata(scratch.path())
            .expect("scratch metadata")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o7777,
            0o2700,
            "the inherited setgid bit was not kept: {mode:o}"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scratch_directory_never_takes_the_output_name() {
        let base = test_base("collision");
        // The next name the allocator would try is the one to reserve; the
        // created directory must skip it.
        let next = NEXT_ID.load(Ordering::Relaxed);
        let reserved = base.join(format!(".reef-{}-{}", std::process::id(), next));
        let scratch = ScratchDir::create(&base, &reserved).expect("create scratch directory");
        assert_ne!(
            scratch.path().file_name(),
            reserved.file_name(),
            "the scratch directory reused the reserved output name"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scratch_directory_creation_is_exclusive() {
        let base = test_base("exclusive");
        let first =
            ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
        assert!(
            make_private_dir(first.path()).is_err(),
            "an existing scratch directory name must not be reused"
        );
        let second = ScratchDir::create(&base, &base.join("prog"))
            .expect("create another scratch directory");
        assert_ne!(first.path(), second.path());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn scratch_directory_removal_is_explicit() {
        let base = test_base("remove");
        let scratch =
            ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
        let path = scratch.path().to_path_buf();
        scratch.remove().expect("remove scratch directory");
        assert!(!path.exists(), "explicit removal left the directory behind");
        let _ = fs::remove_dir_all(&base);
    }

    /// Writes a file holding a 20-byte ELF header with the given class,
    /// endianness, and machine fields.
    fn write_elf(dir: &Path, name: &str, class: u8, data: u8, machine: u16) -> PathBuf {
        let mut header = [0u8; 20];
        header[0..4].copy_from_slice(b"\x7fELF");
        header[4] = class;
        header[5] = data;
        header[6] = 1;
        header[18..20].copy_from_slice(&machine.to_le_bytes());
        let path = dir.join(name);
        fs::write(&path, header).expect("write ELF header");
        path
    }

    #[test]
    fn check_linked_accepts_a_nonempty_linux_x86_64_elf_file() {
        let base = test_base("linked-ok");
        let path = write_elf(&base, "prog", 2, 1, 0x3e);
        assert!(check_linked(&path).is_ok(), "a valid header was refused");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn check_linked_rejects_an_empty_file() {
        let base = test_base("linked-empty");
        let path = base.join("empty");
        fs::write(&path, b"").expect("write empty file");
        let message = check_linked(&path).expect_err("an empty file was accepted");
        assert!(message.contains("empty"), "{message}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn check_linked_rejects_a_missing_file() {
        let base = test_base("linked-missing");
        let message = check_linked(&base.join("absent")).expect_err("a missing file was accepted");
        assert!(message.contains("no output file"), "{message}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn check_linked_rejects_a_non_elf_or_wrong_architecture_file() {
        let base = test_base("linked-bad");
        let text = base.join("text");
        fs::write(&text, b"not an executable at all").expect("write text file");
        assert!(
            check_linked(&text)
                .expect_err("a text file was accepted")
                .contains("not an ELF")
        );
        let short = base.join("short");
        fs::write(&short, b"\x7fEL").expect("write short file");
        assert!(check_linked(&short).is_err(), "a short file was accepted");
        let elf32 = write_elf(&base, "elf32", 1, 1, 0x3e);
        assert!(check_linked(&elf32).is_err(), "a 32-bit ELF was accepted");
        let big_endian = write_elf(&base, "be", 2, 2, 0x3e);
        assert!(
            check_linked(&big_endian).is_err(),
            "a big-endian ELF was accepted"
        );
        let arm = write_elf(&base, "arm", 2, 1, 0xb7);
        assert!(check_linked(&arm).is_err(), "a non-x86-64 ELF was accepted");
        let dir = base.join("dir");
        fs::create_dir(&dir).expect("create directory");
        assert!(
            check_linked(&dir).is_err(),
            "a directory was accepted as a linked output"
        );
        let _ = fs::remove_dir_all(&base);
    }

    // A umask such as 0400 strips the owner read bit from the file cc
    // created; check_linked must add it back on our own scratch file instead
    // of refusing a working link.
    #[cfg(unix)]
    #[test]
    fn check_linked_reads_a_file_without_the_owner_read_bit() {
        use std::os::unix::fs::PermissionsExt;
        let base = test_base("linked-mode");
        let path = write_elf(&base, "prog", 2, 1, 0x3e);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o200)).expect("set mode 0200");
        let before = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(before & 0o400, 0, "the owner read bit was not cleared");
        assert!(
            check_linked(&path).is_ok(),
            "a linked file without the owner read bit was refused"
        );
        let after = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
        assert_ne!(after & 0o400, 0, "the owner read bit was not restored");
        let _ = fs::remove_dir_all(&base);
    }
}
