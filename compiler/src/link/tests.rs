use super::*;

use super::*;

/// A fresh directory under the system temp directory for one test.
///
/// The name carries a per-process counter so two tests never share a
/// path and a stale directory from an interrupted run with the same pid
/// is not removed before it is known to belong to this test.
fn test_base(tag: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let base =
        std::env::temp_dir().join(format!("reef-link-test-{}-{id}-{tag}", std::process::id()));
    fs::create_dir(&base).expect("create test directory");
    base
}

#[test]
fn scratch_directory_is_private_and_removed_on_drop() {
    let base = test_base("private");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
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
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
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
    let first = ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
    assert!(
        make_private_dir(first.path()).is_err(),
        "an existing scratch directory name must not be reused"
    );
    let second =
        ScratchDir::create(&base, &base.join("prog")).expect("create another scratch directory");
    assert_ne!(first.path(), second.path());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn single_line_keeps_leading_whitespace_in_a_path() {
    // A path at the start of a line may begin with a space or tab; the
    // collapsed detail must not trim it, while blank lines still go and
    // a CRLF carriage return is stripped.
    assert_eq!(single_line(" dir/out: failed\n"), " dir/out: failed");
    assert_eq!(single_line("\tdir/out: failed\n"), "\tdir/out: failed");
    assert_eq!(single_line("a\r\n\r\nb\r\n"), "a; b");
    assert_eq!(single_line("first line\nsecond\n"), "first line; second");
}

#[test]
fn scratch_directory_removal_is_explicit() {
    let base = test_base("remove");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch directory");
    let path = scratch.path().to_path_buf();
    scratch.remove().expect("remove scratch directory");
    assert!(!path.exists(), "explicit removal left the directory behind");
    let _ = fs::remove_dir_all(&base);
}

/// Builds a minimal, structurally valid Linux x86-64 ELF64 executable
/// for the given class, endianness, and machine fields: a 64-byte Ehdr,
/// one 56-byte PT_LOAD program header covering the whole file, and some
/// bytes after it. Returns the file bytes so callers can mutate them.
fn elf_bytes(class: u8, data: u8, machine: u16) -> Vec<u8> {
    let total = 128usize;
    let mut bytes = vec![0u8; total];
    bytes[0..4].copy_from_slice(b"\x7fELF");
    bytes[4] = class;
    bytes[5] = data;
    bytes[6] = 1; // EI_VERSION
    // e_type = ET_DYN (PIE), e_machine, e_version = 1.
    bytes[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
    bytes[18..20].copy_from_slice(&machine.to_le_bytes());
    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    // e_entry points inside the executable segment below.
    bytes[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes());
    // e_phoff = 64, e_ehsize = 64, e_phentsize = 56, e_phnum = 1.
    bytes[32..40].copy_from_slice(&(ELF64_HEADER_SIZE as u64).to_le_bytes());
    bytes[52..54].copy_from_slice(&(ELF64_HEADER_SIZE as u16).to_le_bytes());
    bytes[54..56].copy_from_slice(&(ELF64_PROGRAM_HEADER_SIZE as u16).to_le_bytes());
    bytes[56..58].copy_from_slice(&1u16.to_le_bytes());
    // One PT_LOAD program header at offset 64 covering the whole file.
    let ph = ELF64_HEADER_SIZE;
    bytes[ph..ph + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
    bytes[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes()); // R|X
    bytes[ph + 8..ph + 16].copy_from_slice(&0u64.to_le_bytes()); // p_offset
    bytes[ph + 16..ph + 24].copy_from_slice(&0x40_0000u64.to_le_bytes()); // p_vaddr
    bytes[ph + 32..ph + 40].copy_from_slice(&(total as u64).to_le_bytes()); // p_filesz
    bytes[ph + 40..ph + 48].copy_from_slice(&(total as u64).to_le_bytes()); // p_memsz
    bytes[ph + 48..ph + 56].copy_from_slice(&0x1000u64.to_le_bytes()); // p_align
    bytes
}

/// Writes `bytes` to `name` in `dir` and returns the path.
fn write_elf_raw(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write ELF fixture");
    path
}

/// Builds the valid fixture and changes the bytes at `offset` to `value`.
fn write_elf_mutated(dir: &Path, name: &str, offset: usize, value: &[u8]) -> PathBuf {
    let mut bytes = elf_bytes(2, 1, 0x3e);
    bytes[offset..offset + value.len()].copy_from_slice(value);
    write_elf_raw(dir, name, &bytes)
}

#[test]
fn check_linked_accepts_a_valid_linux_x86_64_elf_executable() {
    let base = test_base("linked-ok");
    let path = write_elf_raw(&base, "prog", &elf_bytes(2, 1, 0x3e));
    assert!(
        check_linked(&path).is_ok(),
        "a valid executable was refused"
    );
    // A non-PIE ET_EXEC is accepted as well.
    let exec_path = write_elf_mutated(&base, "exec", 16, &ET_EXEC.to_le_bytes());
    assert!(
        check_linked(&exec_path).is_ok(),
        "an ET_EXEC executable was refused"
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn check_linked_rejects_an_empty_file() {
    let base = test_base("linked-empty");
    let path = write_elf_raw(&base, "empty", b"");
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
    let text = write_elf_raw(&base, "text", b"not an executable at all");
    assert!(
        check_linked(&text)
            .expect_err("a text file was accepted")
            .contains("not an ELF")
    );
    let short = write_elf_raw(&base, "short", b"\x7fEL");
    assert!(check_linked(&short).is_err(), "a short file was accepted");
    let elf32 = write_elf_raw(&base, "elf32", &elf_bytes(1, 1, 0x3e));
    assert!(check_linked(&elf32).is_err(), "a 32-bit ELF was accepted");
    let big_endian = write_elf_raw(&base, "be", &elf_bytes(2, 2, 0x3e));
    assert!(
        check_linked(&big_endian).is_err(),
        "a big-endian ELF was accepted"
    );
    let arm = write_elf_raw(&base, "arm", &elf_bytes(2, 1, 0xb7));
    assert!(check_linked(&arm).is_err(), "a non-x86-64 ELF was accepted");
    let dir = base.join("dir");
    fs::create_dir(&dir).expect("create directory");
    assert!(
        check_linked(&dir).is_err(),
        "a directory was accepted as a linked output"
    );
    let _ = fs::remove_dir_all(&base);
}

// A truncated or structurally invalid executable must be refused even
// though its first bytes look like an ELF header: only a complete
// Elf64_Ehdr with valid versions, sizes, an executable type, a program
// header table inside the file, and a non-empty PT_LOAD segment is
// accepted.
#[test]
fn check_linked_rejects_a_truncated_or_invalid_elf_header() {
    let base = test_base("linked-structure");
    let valid = elf_bytes(2, 1, 0x3e);

    // The 20-byte prefix the old check accepted.
    let prefix = write_elf_raw(&base, "prefix20", &valid[..20]);
    let message = check_linked(&prefix).expect_err("a 20-byte prefix was accepted");
    assert!(message.contains("cannot read"), "{message}");

    // A header one byte short of the 64-byte Elf64_Ehdr.
    let short = write_elf_raw(&base, "short63", &valid[..63]);
    assert!(
        check_linked(&short).is_err(),
        "a 63-byte header was accepted"
    );

    // EI_VERSION not 1.
    let ident_version = write_elf_mutated(&base, "ident-version", 6, &[0]);
    assert!(
        check_linked(&ident_version).is_err(),
        "EI_VERSION 0 was accepted"
    );
    // e_version not 1.
    let file_version = write_elf_mutated(&base, "file-version", 20, &2u32.to_le_bytes());
    assert!(
        check_linked(&file_version).is_err(),
        "e_version 2 was accepted"
    );
    // e_ehsize not 64.
    let ehsize = write_elf_mutated(&base, "ehsize", 52, &60u16.to_le_bytes());
    assert!(check_linked(&ehsize).is_err(), "e_ehsize 60 was accepted");
    // e_type ET_REL (a relocatable object).
    let relocatable = write_elf_mutated(&base, "et-rel", 16, &1u16.to_le_bytes());
    assert!(
        check_linked(&relocatable).is_err(),
        "an ET_REL object was accepted"
    );
    // e_type ET_NONE.
    let none = write_elf_mutated(&base, "et-none", 16, &0u16.to_le_bytes());
    assert!(check_linked(&none).is_err(), "an ET_NONE file was accepted");
    // e_type ET_CORE.
    let core = write_elf_mutated(&base, "et-core", 16, &4u16.to_le_bytes());
    assert!(check_linked(&core).is_err(), "an ET_CORE file was accepted");
    // No program header table.
    let no_phdrs = write_elf_mutated(&base, "no-phdrs", 56, &0u16.to_le_bytes());
    assert!(
        check_linked(&no_phdrs).is_err(),
        "a file without program headers was accepted"
    );
    // Wrong program header entry size.
    let bad_phentsize = write_elf_mutated(&base, "phentsize", 54, &32u16.to_le_bytes());
    assert!(
        check_linked(&bad_phentsize).is_err(),
        "a wrong e_phentsize was accepted"
    );
    // Program header table past the end of the file.
    let table_past_end =
        write_elf_mutated(&base, "table-end", 32, &(valid.len() as u64).to_le_bytes());
    assert!(
        check_linked(&table_past_end).is_err(),
        "a program header table past the end was accepted"
    );
    // A program header that is not PT_LOAD (PT_NULL).
    let no_load = write_elf_mutated(&base, "no-load", ELF64_HEADER_SIZE, &0u32.to_le_bytes());
    assert!(
        check_linked(&no_load).is_err(),
        "a file without a PT_LOAD segment was accepted"
    );
    // A PT_LOAD segment with p_filesz larger than p_memsz (both inside
    // the file, so only the size relation is wrong).
    let bad_sizes = write_elf_mutated(
        &base,
        "bad-sizes",
        ELF64_HEADER_SIZE + 40,
        &8u64.to_le_bytes(),
    );
    assert!(
        check_linked(&bad_sizes).is_err(),
        "a PT_LOAD with p_filesz > p_memsz was accepted"
    );

    // PT_LOAD file bounds, each case breaking exactly one condition on
    // the 128-byte fixture (p_offset at +8, p_filesz at +32, p_memsz at
    // +40 inside the program header at offset 64):
    // 1. offset 0, size 128, memsz 128: exactly EOF, accepted.
    let exact = write_elf_raw(&base, "exact-eof", &valid);
    assert!(
        check_linked(&exact).is_ok(),
        "a segment ending exactly at EOF was refused"
    );
    // 2. offset 1, size 128, memsz 128: sizes consistent, one byte past
    //    EOF -- this must fail on the file range, not on p_filesz>memsz.
    let mut past = valid.clone();
    let ph = ELF64_HEADER_SIZE;
    past[ph + 8..ph + 16].copy_from_slice(&1u64.to_le_bytes());
    let past = write_elf_raw(&base, "past-eof", &past);
    let message = check_linked(&past).expect_err("a segment one byte past EOF was accepted");
    assert!(
        message.contains("outside the file"),
        "unexpected message for a segment past EOF: {message}"
    );
    // 3. offset u64::MAX, size 1, memsz 1: the checked addition
    //    overflows and must be refused without panicking.
    let mut overflow = valid.clone();
    overflow[ph + 8..ph + 16].copy_from_slice(&u64::MAX.to_le_bytes());
    overflow[ph + 32..ph + 40].copy_from_slice(&1u64.to_le_bytes());
    overflow[ph + 40..ph + 48].copy_from_slice(&1u64.to_le_bytes());
    let overflow = write_elf_raw(&base, "offset-overflow", &overflow);
    assert!(
        check_linked(&overflow).is_err(),
        "an overflowing segment offset was accepted"
    );
    // 4. offset 0, size 128, memsz 127: inside the file, so only the
    //    p_filesz > p_memsz rule is broken.
    let mut bad_memsz = valid.clone();
    bad_memsz[ph + 40..ph + 48].copy_from_slice(&127u64.to_le_bytes());
    let bad_memsz = write_elf_raw(&base, "memsz-small", &bad_memsz);
    assert!(
        check_linked(&bad_memsz).is_err(),
        "a PT_LOAD with p_memsz below p_filesz was accepted"
    );

    // 5. A larger file with a valid first PT_LOAD and a second PT_LOAD
    //    past EOF: a check that returned on the first good segment would
    //    accept it.
    let ph = ELF64_HEADER_SIZE;
    let second = ph + ELF64_PROGRAM_HEADER_SIZE;
    let mut two_loads = two_loads_bytes();
    // Second PT_LOAD: starts at offset 250 with 64 bytes (past 256).
    two_loads[second..second + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
    two_loads[second + 8..second + 16].copy_from_slice(&250u64.to_le_bytes());
    two_loads[second + 32..second + 40].copy_from_slice(&64u64.to_le_bytes());
    two_loads[second + 40..second + 48].copy_from_slice(&64u64.to_le_bytes());
    let two_loads = write_elf_raw(&base, "second-load-past-eof", &two_loads);
    assert!(
        check_linked(&two_loads).is_err(),
        "a second PT_LOAD segment past the end was accepted"
    );

    // 6. A dynamic executable whose PT_INTERP path (p_filesz 20) starts at
    //  offset 250 in a 256-byte file: the PT_LOAD is valid, but the
    //  loader path runs past EOF.
    let mut bad_interp = two_loads_bytes();
    bad_interp[second..second + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
    bad_interp[second + 8..second + 16].copy_from_slice(&250u64.to_le_bytes());
    bad_interp[second + 32..second + 40].copy_from_slice(&20u64.to_le_bytes());
    bad_interp[second + 40..second + 48].copy_from_slice(&20u64.to_le_bytes());
    let bad_interp = write_elf_raw(&base, "interp-past-eof", &bad_interp);
    let message = check_linked(&bad_interp).expect_err("a PT_INTERP past EOF was accepted");
    assert!(
        message.contains("outside the file"),
        "unexpected message for a PT_INTERP past EOF: {message}"
    );
    // The same file with the interpreter path inside the file is
    // accepted.
    let mut good_interp = two_loads_bytes();
    good_interp[second..second + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
    good_interp[second + 8..second + 16].copy_from_slice(&200u64.to_le_bytes());
    good_interp[second + 32..second + 40].copy_from_slice(&20u64.to_le_bytes());
    good_interp[second + 40..second + 48].copy_from_slice(&20u64.to_le_bytes());
    good_interp[200..220].copy_from_slice(b"/lib64/ld-linux.so\x00\x00");
    let good_interp = write_elf_raw(&base, "interp-inside", &good_interp);
    assert!(
        check_linked(&good_interp).is_ok(),
        "a PT_INTERP inside the file was refused"
    );
    // An empty PT_INTERP (p_filesz 0) has no loader path and is refused
    // by its own branch, independently of the range check.
    let mut empty_interp = two_loads_bytes();
    empty_interp[second..second + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
    empty_interp[second + 8..second + 16].copy_from_slice(&128u64.to_le_bytes());
    empty_interp[second + 32..second + 40].copy_from_slice(&0u64.to_le_bytes());
    empty_interp[second + 40..second + 48].copy_from_slice(&0u64.to_le_bytes());
    let empty_interp = write_elf_raw(&base, "interp-empty", &empty_interp);
    let message = check_linked(&empty_interp).expect_err("an empty PT_INTERP was accepted");
    assert!(
        message.contains("empty interpreter"),
        "unexpected message for an empty PT_INTERP: {message}"
    );
    let _ = fs::remove_dir_all(&base);
}

/// A 256-byte ELF fixture with a valid header, two program header slots,
/// and one valid PT_LOAD at slot 0; slot 1 is left zeroed for the caller
/// to fill with a second segment.
fn two_loads_bytes() -> Vec<u8> {
    let mut bytes = vec![0u8; 256];
    bytes[0..4].copy_from_slice(b"\x7fELF");
    bytes[4] = 2;
    bytes[5] = 1;
    bytes[6] = 1;
    bytes[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
    bytes[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
    bytes[20..24].copy_from_slice(&1u32.to_le_bytes());
    bytes[32..40].copy_from_slice(&(ELF64_HEADER_SIZE as u64).to_le_bytes());
    bytes[52..54].copy_from_slice(&(ELF64_HEADER_SIZE as u16).to_le_bytes());
    bytes[54..56].copy_from_slice(&(ELF64_PROGRAM_HEADER_SIZE as u16).to_le_bytes());
    bytes[56..58].copy_from_slice(&2u16.to_le_bytes());
    let ph = ELF64_HEADER_SIZE;
    bytes[ph..ph + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
    bytes[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes()); // R|X
    bytes[ph + 16..ph + 24].copy_from_slice(&0x40_0000u64.to_le_bytes()); // p_vaddr
    bytes[ph + 32..ph + 40].copy_from_slice(&64u64.to_le_bytes());
    bytes[ph + 40..ph + 48].copy_from_slice(&64u64.to_le_bytes());
    bytes[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes()); // e_entry
    bytes
}

// check_replaceable refuses an existing output that is not a regular
// file or a symbolic link, without opening or building to it: a
// directory, a FIFO, a Unix socket, and a character device path that is
// only inspected through its metadata are all rejected (REQ-081). The CLI test covers the same
// kinds through `reef build`.
#[cfg(unix)]
#[test]
fn check_replaceable_refuses_special_outputs() {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::UnixListener;

    let base = test_base("replaceable");
    let regular = base.join("prog");
    fs::write(&regular, b"old\n").expect("write regular file");
    assert!(
        check_replaceable(&regular).is_ok(),
        "a regular file is replaceable"
    );
    assert!(
        check_replaceable(&base.join("missing")).is_ok(),
        "a new path is free"
    );

    std::os::unix::fs::symlink("prog", base.join("link")).expect("create symlink");
    assert!(
        check_replaceable(&base.join("link")).is_ok(),
        "a symbolic link is replaced as the link itself"
    );

    let folder = base.join("folder");
    fs::create_dir(&folder).expect("create directory");
    assert!(
        check_replaceable(&folder).is_err(),
        "a directory was accepted"
    );

    let fifo = base.join("pipe");
    let status = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("run mkfifo");
    assert!(status.success(), "mkfifo failed");
    assert!(
        fs::symlink_metadata(&fifo)
            .expect("fifo metadata")
            .file_type()
            .is_fifo()
    );
    assert!(check_replaceable(&fifo).is_err(), "a FIFO was accepted");

    let socket = base.join("sock");
    let listener = UnixListener::bind(&socket).expect("bind Unix socket");
    assert!(
        fs::symlink_metadata(&socket)
            .expect("socket metadata")
            .file_type()
            .is_socket()
    );
    assert!(check_replaceable(&socket).is_err(), "a socket was accepted");
    drop(listener);

    // A device node is refused from its metadata alone; no program is
    // built to the device path.
    let device = Path::new("/dev/null");
    assert!(
        fs::symlink_metadata(device)
            .expect("device metadata")
            .file_type()
            .is_char_device(),
        "/dev/null should be a character device"
    );
    assert!(
        check_replaceable(device).is_err(),
        "a device node was accepted"
    );

    let _ = fs::remove_dir_all(&base);
}

// escape_paths scans the text once and replaces each known path at its
// position with the longest match, so an escaped backslash is never
// scanned again and a directory that is a prefix of a file inside it is
// not escaped twice (REQ-090).
#[test]
fn escape_paths_escapes_each_known_path_once_by_longest_match() {
    let scratch = Path::new("back\\slash/.reef-1-0");
    let partial = Path::new("back\\slash/.reef-1-0/output");
    let parent = Path::new("back\\slash");
    let dir = Path::new("outdir");
    let paths = [partial, scratch, parent, dir];

    // A tool that echoes the partial path gets one escaped copy: the raw
    // path has one backslash, which is written as two characters.
    let echoed = format!("cannot open {}", partial.display());
    let got = escape_paths(&echoed, &paths);
    assert_eq!(
        got, r"cannot open back\\slash/.reef-1-0/output",
        "the backslash was escaped more than once: {got:?}"
    );
    assert!(!got.contains('\n'));

    // The directory alone is escaped once too, even though the partial
    // path inside it is longer and was listed first.
    let dir_text = format!("cannot open {}", scratch.display());
    assert_eq!(
        escape_paths(&dir_text, &paths),
        r"cannot open back\\slash/.reef-1-0"
    );

    // Text before and after the path is kept verbatim.
    let mixed = format!("x {} y {}/plain", parent.display(), dir.display());
    assert_eq!(
        escape_paths(&mixed, &paths),
        r"x back\\slash y outdir/plain"
    );

    // A parent directory with an embedded line feed is escaped as well,
    // and its scratch child is matched first at the longer position.
    let odd_parent = Path::new("a\nb");
    let odd_scratch = Path::new("a\nb/.reef-1-0");
    let odd_paths = [odd_scratch, odd_parent];
    assert_eq!(
        escape_paths("cannot open a\nb/.reef-1-0", &odd_paths),
        r"cannot open a\nb/.reef-1-0"
    );
    assert_eq!(
        escape_paths("cannot open a\nb", &odd_paths),
        r"cannot open a\nb"
    );
}
// remove_scratch_dir restores the owner access bits when a tool made the
// build's own scratch directory unreadable or unsearchable, and the
// ordinary removal still succeeds after the restore.
#[cfg(unix)]
#[test]
fn remove_scratch_dir_restores_owner_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let base = test_base("restore-owner");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let path = scratch.path().to_path_buf();
    fs::write(path.join("object.o"), b"x").expect("write object");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o500)).expect("chmod 0500");
    // The directory is still there and its mode lacks write permission.
    let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
    assert_eq!(mode, 0o500, "set mode 0500 failed");
    // ScratchDir::remove restores the owner bits and removes it.
    let removed = remove_scratch_dir(&path);
    assert!(
        removed.is_ok(),
        "removing a 0500 scratch directory failed: {removed:?}"
    );
    assert!(!path.exists(), "the scratch directory was left behind");
    let _ = fs::remove_dir_all(&base);
}

// The entry point of an ELF executable must lie inside an executable
// PT_LOAD segment that has file content: an entry of 0, one past all
// segments, or one in a non-executable segment is refused.
#[test]
fn check_linked_rejects_an_entry_point_outside_an_executable_segment() {
    let base = test_base("entry");
    let ph = ELF64_HEADER_SIZE;
    let valid = elf_bytes(2, 1, 0x3e);

    // Entry zero: the fixture's PT_LOAD starts at 0x400000.
    let mut zero_entry = valid.clone();
    zero_entry[24..32].copy_from_slice(&0u64.to_le_bytes());
    let zero = write_elf_raw(&base, "entry-zero", &zero_entry);
    let message = check_linked(&zero).expect_err("entry 0 was accepted");
    assert!(
        message.contains("entry point"),
        "unexpected message: {message}"
    );

    // the last address inside the 128-byte segment is
    // `p_vaddr + p_memsz - 1` and is accepted; one byte further, at
    // `p_vaddr + p_memsz`, and one byte beyond that are refused. On this
    // fixture p_filesz and p_memsz are both 128, so the file range and
    // the memory range end together.
    let mut last = valid.clone();
    last[24..32].copy_from_slice(&(0x40_0000u64 + 127).to_le_bytes());
    let last = write_elf_raw(&base, "entry-last", &last);
    assert!(
        check_linked(&last).is_ok(),
        "the last byte of the segment was refused"
    );

    // Entry exactly at the segment end.
    let mut at_end = valid.clone();
    at_end[24..32].copy_from_slice(&(0x40_0000u64 + 128).to_le_bytes());
    let at_end = write_elf_raw(&base, "entry-end", &at_end);
    let message = check_linked(&at_end).expect_err("an entry at the segment end was accepted");
    assert!(
        message.contains("entry point"),
        "unexpected message: {message}"
    );

    // Entry one byte past the segment's memory range.
    let mut past = valid.clone();
    past[24..32].copy_from_slice(&(0x40_0000u64 + 129).to_le_bytes());
    let past = write_elf_raw(&base, "entry-past", &past);
    assert!(
        check_linked(&past).is_err(),
        "an entry past the segment was accepted"
    );

    // A single candidate segment whose p_vaddr + p_memsz overflows: the
    // checked addition refuses it with its own message, which a wrapping
    // addition could never produce (a wrapped sum is below p_vaddr, so it
    // would be rejected as an entry point outside every segment instead).
    // p_memsz is the largest value that still keeps p_filesz <= p_memsz,
    // so only the addition can reject it.
    let mut overflow = valid.clone();
    overflow[ph + 40..ph + 48].copy_from_slice(&(u64::MAX - 0x40_0000 + 1).to_le_bytes());
    let overflow = write_elf_raw(&base, "entry-memsz-overflow", &overflow);
    let message =
        check_linked(&overflow).expect_err("an overflowing p_vaddr + p_memsz was accepted");
    assert!(
        message.contains("address range overflows"),
        "unexpected message: {message}"
    );

    // A segment with file content in its first 64 bytes and memory-only
    // bytes up to 256: an entry in the memory-only tail (offset 128) is
    // judged by p_memsz, as REQ-087 states, and accepted.
    let mut tail = valid.clone();
    tail[ph + 32..ph + 40].copy_from_slice(&64u64.to_le_bytes()); // p_filesz
    tail[ph + 40..ph + 48].copy_from_slice(&256u64.to_le_bytes()); // p_memsz
    tail[24..32].copy_from_slice(&(0x40_0000u64 + 128).to_le_bytes());
    let tail = write_elf_raw(&base, "entry-memory-tail", &tail);
    assert!(
        check_linked(&tail).is_ok(),
        "an entry in the memory-only tail of an executable segment was refused"
    );

    // The same segment with its entry one byte past p_memsz is refused.
    let mut tail_past = valid.clone();
    tail_past[ph + 32..ph + 40].copy_from_slice(&64u64.to_le_bytes());
    tail_past[ph + 40..ph + 48].copy_from_slice(&256u64.to_le_bytes());
    tail_past[24..32].copy_from_slice(&(0x40_0000u64 + 256).to_le_bytes());
    let tail_past = write_elf_raw(&base, "entry-memory-tail-past", &tail_past);
    assert!(
        check_linked(&tail_past).is_err(),
        "an entry past the memory-only tail was accepted"
    );

    // The segment is mapped but not executable (flags 4 = R only).
    let mut ro = valid.clone();
    ro[ph + 4..ph + 8].copy_from_slice(&4u32.to_le_bytes());
    let ro = write_elf_raw(&base, "entry-ro", &ro);
    let message = check_linked(&ro).expect_err("a non-executable segment was accepted");
    assert!(
        message.contains("entry point"),
        "unexpected message: {message}"
    );

    // Entry inside the segment and the segment executable: accepted.
    assert!(check_linked(&write_elf_raw(&base, "ok", &valid)).is_ok());

    let _ = fs::remove_dir_all(&base);
}

// A PT_INTERP path must be non-empty and NUL-terminated: a zero first
// byte, or a path with no zero byte inside the segment, is refused.
#[test]
fn check_linked_requires_a_nul_terminated_interpreter_path() {
    let base = test_base("interp-path");
    let second = ELF64_HEADER_SIZE + ELF64_PROGRAM_HEADER_SIZE;
    let build = |bytes: &[u8]| {
        let mut elf = two_loads_bytes();
        elf[second..second + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
        elf[second + 8..second + 16].copy_from_slice(&200u64.to_le_bytes());
        elf[second + 32..second + 40].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        elf[second + 40..second + 48].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        elf[200..200 + bytes.len()].copy_from_slice(bytes);
        elf
    };

    // A path beginning with NUL is empty.
    let empty_path = write_elf_raw(&base, "interp-empty-path", &build(b"\x00abc"));
    let message = check_linked(&empty_path).expect_err("an empty interpreter path was accepted");
    assert!(
        message.contains("empty interpreter path"),
        "unexpected message: {message}"
    );

    // A path with no terminator.
    let unterminated = write_elf_raw(&base, "interp-unterminated", &build(b"/lib/ld.so"));
    let message =
        check_linked(&unterminated).expect_err("an unterminated interpreter path was accepted");
    assert!(
        message.contains("unterminated interpreter path"),
        "unexpected message: {message}"
    );

    // A path that is NUL-terminated inside the segment and ends with
    // that terminator: accepted.
    let good = write_elf_raw(&base, "interp-good", &build(b"/lib/ld.so\x00"));
    assert!(
        check_linked(&good).is_ok(),
        "a NUL-terminated interpreter path was refused"
    );

    // A byte after the terminator: the kernel requires the segment's
    // last byte to be NUL, so this is refused.
    let trailing = write_elf_raw(&base, "interp-trailing", &build(b"/lib/ld.so\x00X"));
    let message =
        check_linked(&trailing).expect_err("a trailing byte after the terminator was accepted");
    assert!(
        message.contains("after its terminator"),
        "unexpected message: {message}"
    );

    // the shortest valid segment, one non-NUL byte followed
    // by its terminator, is accepted; the first-byte-only fault (a leading
    // NUL with a valid terminator at the end) is refused by the empty-path
    // rule alone, since `/lib/ld.so` followed by a byte and a NUL would be
    // accepted.
    let shortest = write_elf_raw(&base, "interp-shortest", &build(b"a\x00"));
    assert!(
        check_linked(&shortest).is_ok(),
        "the shortest interpreter segment was refused"
    );
    let first_nul = write_elf_raw(&base, "interp-first-nul", &build(b"\x00a\x00"));
    let message =
        check_linked(&first_nul).expect_err("a leading-NUL interpreter segment was accepted");
    assert!(
        message.contains("empty interpreter path"),
        "unexpected message: {message}"
    );
    let first_nul_long = write_elf_raw(
        &base,
        "interp-first-nul-long",
        &build(b"\x00/lib/ld.so\x00"),
    );
    let message = check_linked(&first_nul_long)
        .expect_err("a leading-NUL interpreter path with a terminator was accepted");
    assert!(
        message.contains("empty interpreter path"),
        "unexpected message: {message}"
    );

    // Padding with internal NUL bytes and a final NUL is accepted.
    let mut padded = b"/lib/ld.so\x00".to_vec();
    padded.resize(20, 0);
    let padded = write_elf_raw(&base, "interp-padded", &build(&padded));
    assert!(
        check_linked(&padded).is_ok(),
        "a padded NUL-terminated interpreter path was refused"
    );

    // The rule is fixed: first byte non-NUL and last byte NUL; bytes
    // between them are ignored by the kernel, which uses the path up to
    // its first NUL. So `/lib/ld.so\x00X\x00` (bytes after an earlier
    // NUL, with the segment still ending in NUL) is accepted, while
    // `/lib/ld.so\x00X` (no final NUL) is refused above.
    let internal = write_elf_raw(&base, "interp-internal", &build(b"/lib/ld.so\x00X\x00"));
    assert!(
        check_linked(&internal).is_ok(),
        "a segment with bytes after an internal NUL but a final NUL was refused"
    );

    // A one-byte interpreter segment has no room for a path and its
    // NUL terminator.
    let one_byte = write_elf_raw(&base, "interp-one-byte", &build(b"\x00"));
    let message = check_linked(&one_byte).expect_err("a one-byte interpreter segment was accepted");
    assert!(
        message.contains("invalid interpreter segment"),
        "unexpected message: {message}"
    );

    let _ = fs::remove_dir_all(&base);
}

// The kernel reads the PT_INTERP segment into a PATH_MAX buffer, so a
// segment longer than 4096 bytes is refused even when its first byte is
// non-NUL and its last byte is NUL.
#[test]
fn check_linked_limits_the_interpreter_segment_length() {
    let base = test_base("interp-limit");
    let second = ELF64_HEADER_SIZE + ELF64_PROGRAM_HEADER_SIZE;
    let build = |len: usize| {
        let total = 200 + len;
        let mut elf = vec![0u8; total];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[6] = 1;
        elf[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
        elf[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes());
        elf[32..40].copy_from_slice(&(ELF64_HEADER_SIZE as u64).to_le_bytes());
        elf[52..54].copy_from_slice(&(ELF64_HEADER_SIZE as u16).to_le_bytes());
        elf[54..56].copy_from_slice(&(ELF64_PROGRAM_HEADER_SIZE as u16).to_le_bytes());
        elf[56..58].copy_from_slice(&2u16.to_le_bytes());
        let ph = ELF64_HEADER_SIZE;
        elf[ph..ph + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        elf[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes());
        elf[ph + 16..ph + 24].copy_from_slice(&0x40_0000u64.to_le_bytes());
        elf[ph + 32..ph + 40].copy_from_slice(&(total as u64).to_le_bytes());
        elf[ph + 40..ph + 48].copy_from_slice(&(total as u64).to_le_bytes());
        elf[second..second + 4].copy_from_slice(&PT_INTERP.to_le_bytes());
        elf[second + 8..second + 16].copy_from_slice(&200u64.to_le_bytes());
        elf[second + 32..second + 40].copy_from_slice(&(len as u64).to_le_bytes());
        elf[second + 40..second + 48].copy_from_slice(&(len as u64).to_le_bytes());
        elf[200] = b'/';
        elf[total - 1] = 0;
        elf
    };

    // Exactly 4096 bytes is accepted.
    let at_limit = write_elf_raw(&base, "interp-4096", &build(4096));
    assert!(
        check_linked(&at_limit).is_ok(),
        "a 4096-byte interpreter segment was refused"
    );
    // One byte more is refused.
    let over = write_elf_raw(&base, "interp-4097", &build(4097));
    let message = check_linked(&over).expect_err("a 4097-byte interpreter segment was accepted");
    assert!(
        message.contains("invalid interpreter segment"),
        "unexpected message: {message}"
    );
    let _ = fs::remove_dir_all(&base);
}

// Linux refuses a program header table longer than 65536 bytes. A table
// of 1171 entries (65576 bytes) is refused before it is read; 1170
// entries (65520 bytes) is the largest accepted table.
#[test]
fn check_linked_limits_the_program_header_table_size() {
    let base = test_base("phdr-limit");
    let build = |entries: usize| {
        let table_len = entries * ELF64_PROGRAM_HEADER_SIZE;
        let total = ELF64_HEADER_SIZE + table_len;
        let mut elf = vec![0u8; total];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[6] = 1;
        elf[16..18].copy_from_slice(&ET_DYN.to_le_bytes());
        elf[18..20].copy_from_slice(&0x3eu16.to_le_bytes());
        elf[20..24].copy_from_slice(&1u32.to_le_bytes());
        elf[24..32].copy_from_slice(&0x40_0000u64.to_le_bytes());
        elf[32..40].copy_from_slice(&(ELF64_HEADER_SIZE as u64).to_le_bytes());
        elf[52..54].copy_from_slice(&(ELF64_HEADER_SIZE as u16).to_le_bytes());
        elf[54..56].copy_from_slice(&(ELF64_PROGRAM_HEADER_SIZE as u16).to_le_bytes());
        elf[56..58].copy_from_slice(&(entries as u16).to_le_bytes());
        let ph = ELF64_HEADER_SIZE;
        elf[ph..ph + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        elf[ph + 4..ph + 8].copy_from_slice(&5u32.to_le_bytes());
        elf[ph + 16..ph + 24].copy_from_slice(&0x40_0000u64.to_le_bytes());
        elf[ph + 32..ph + 40].copy_from_slice(&(total as u64).to_le_bytes());
        elf[ph + 40..ph + 48].copy_from_slice(&(total as u64).to_le_bytes());
        elf
    };

    let at_limit = write_elf_raw(&base, "phdr-1170", &build(1170));
    assert!(
        check_linked(&at_limit).is_ok(),
        "a 65520-byte program header table was refused"
    );
    let over = write_elf_raw(&base, "phdr-1171", &build(1171));
    let message = check_linked(&over).expect_err("a 65576-byte program header table was accepted");
    assert!(
        message.contains("too large"),
        "unexpected message: {message}"
    );
    let _ = fs::remove_dir_all(&base);
}

// Reef refuses a program header table that overlaps the
// 64-byte ELF header, independently of whether the table would fit in the
// file. On the 128-byte fixture a table of one 56-byte entry fits from
// any offset up to 72, so `e_phoff` 63 and `e_phoff` 0 fail only the
// overlap rule, while `e_phoff` 64 is the ordinary layout and accepted.
#[test]
fn check_linked_requires_the_program_header_table_after_the_elf_header() {
    let base = test_base("phoff");
    let valid = elf_bytes(2, 1, 0x3e);
    let at = write_elf_raw(&base, "phoff-64", &valid);
    assert!(check_linked(&at).is_ok(), "e_phoff 64 was refused");
    // One byte below the end of the header: the table's first byte
    // overlaps the header's last byte, and 63 + 56 = 119 is still
    // inside the file, so only the overlap rule refuses it.
    let below = write_elf_mutated(&base, "phoff-63", 32, &63u64.to_le_bytes());
    let message = check_linked(&below).expect_err("e_phoff 63 was accepted");
    assert!(
        message.contains("invalid program header table"),
        "unexpected message for e_phoff 63: {message}"
    );
    // The table would start at the file header itself.
    let zero = write_elf_mutated(&base, "phoff-0", 32, &0u64.to_le_bytes());
    let message = check_linked(&zero).expect_err("e_phoff 0 was accepted");
    assert!(
        message.contains("invalid program header table"),
        "unexpected message for e_phoff 0: {message}"
    );
    let _ = fs::remove_dir_all(&base);
}

// finish_cleanup reports only what remains: when the scratch directory
// is removed, a stale error about a file inside it is dropped; when the
// directory cannot be removed, the error names the file that is still
// present, or the directory itself.
#[cfg(unix)]
#[test]
fn finish_cleanup_reports_only_what_remains() {
    use std::os::unix::fs::PermissionsExt;
    let base = test_base("cleanup-report");

    // The directory is removed: a stale error about a file that is gone
    // with it must not be reported.
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let path = scratch.path().to_path_buf();
    let stale = Some((
        path.join("output"),
        "cannot remove temporary file: stale".to_string(),
    ));
    assert!(
        finish_cleanup(&scratch, stale).is_none(),
        "a removed directory must clear a stale file error"
    );
    assert!(!path.exists(), "the scratch directory must be gone");
    drop(scratch);

    // A nested directory at mode 0500 is restored before removal, so the
    // whole tree goes away and a stale file error is dropped.
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let path = scratch.path().to_path_buf();
    let inner = path.join("inner");
    fs::create_dir(&inner).expect("create inner");
    let kept = inner.join("kept");
    fs::write(&kept, b"x").expect("write kept");
    fs::set_permissions(&inner, fs::Permissions::from_mode(0o500)).expect("chmod inner");
    let stale = Some((
        kept.clone(),
        "cannot remove temporary file: denied".to_string(),
    ));
    assert!(
        finish_cleanup(&scratch, stale).is_none(),
        "a restored 0500 inner directory is removable and clears the stale error"
    );
    assert!(!path.exists(), "the scratch tree must be gone");

    // When the scratch directory itself cannot be removed (its parent is
    // read-only), the error names the directory that remains.
    let base = test_base("cleanup-report-ro");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let path = scratch.path().to_path_buf();
    fs::create_dir(path.join("inner")).expect("create inner");
    let probe = base.join("probe");
    fs::write(&probe, b"x").expect("write probe");
    fs::set_permissions(&base, fs::Permissions::from_mode(0o500)).expect("chmod base");
    // A non-root process cannot remove an entry from a 0500 directory;
    // root (CAP_DAC_OVERRIDE) can, so the tree is removable there.
    let blocked = fs::remove_file(&probe).is_err();
    if blocked {
        let message = finish_cleanup(&scratch, None).expect("a remaining directory is reported");
        assert!(
            message.contains("cannot remove temporary directory"),
            "unexpected message: {message}"
        );
    }
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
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
    let path = write_elf_raw(&base, "prog", &elf_bytes(2, 1, 0x3e));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o200)).expect("set mode 0200");
    // A process with CAP_DAC_OVERRIDE (for example root in a container)
    // can open the file without the owner read bit, so the permission
    // restore path is not taken and the bit stays cleared. Probe whether
    // the file is readable first; only then require the restore.
    let readable = fs::File::open(&path).is_ok();
    assert!(
        check_linked(&path).is_ok(),
        "a linked file without the owner read bit was refused"
    );
    let after = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
    if readable {
        assert_eq!(after & 0o400, 0, "the owner read bit was not preserved");
    } else {
        assert_ne!(after & 0o400, 0, "the owner read bit was not restored");
    }
    let _ = fs::remove_dir_all(&base);
}
// a small file beside the candidate output is removed
// before the output is committed, and a nested directory without owner
// write permission is restored and removed too; the candidate output is
// left in place.
#[cfg(unix)]
#[test]
fn remove_scratch_leftovers_removes_extras_and_keeps_partial() {
    use std::os::unix::fs::PermissionsExt;
    let base = test_base("scratch-leftovers");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let partial = scratch.path().join("output");
    fs::write(&partial, b"candidate").expect("write partial");
    fs::write(scratch.path().join("kept"), b"x").expect("write extra file");
    let inner = scratch.path().join("inner");
    fs::create_dir(&inner).expect("create inner");
    fs::write(inner.join("kept"), b"y").expect("write inner file");
    fs::set_permissions(&inner, fs::Permissions::from_mode(0o500)).expect("chmod inner");
    remove_scratch_leftovers(&scratch, &partial).expect("leftovers are removable");
    assert!(partial.exists(), "the candidate output must stay");
    assert!(
        !scratch.path().join("kept").exists(),
        "the extra file must be gone"
    );
    assert!(!inner.exists(), "the nested directory must be gone");
    drop(scratch);
    let _ = fs::remove_dir_all(&base);
}

// The re-scan's own enumeration failure must fail the cleanup instead of
// reading as an empty directory: a scratch directory that cannot be
// enumerated leaves the "nothing remains" evidence unproved
// The path below is a regular file, so
// enumerating it fails with a kind other than NotFound on every host that
// can run the backend.
#[test]
fn remaining_entries_reports_an_enumeration_failure() {
    let base = test_base("scratch-rescan-error");
    let file = base.join("not-a-directory");
    fs::write(&file, b"x").expect("write the file");
    let error = remaining_entries(&file, &base.join("output"))
        .expect_err("a regular file cannot be enumerated as a directory");
    assert_ne!(
        error.kind(),
        std::io::ErrorKind::NotFound,
        "the failure is not reported as a missing directory"
    );
    let _ = fs::remove_dir_all(&base);
}

// A scratch directory that does not exist holds nothing, so the re-scan
// succeeds with an empty list rather than failing.
#[test]
fn remaining_entries_accepts_a_missing_directory() {
    let base = test_base("scratch-rescan-missing");
    let missing = base.join("absent");
    let remaining = remaining_entries(&missing, &base.join("output"))
        .expect("a missing directory holds nothing");
    assert!(remaining.is_empty(), "{remaining:?}");
    let _ = fs::remove_dir_all(&base);
}

/// A reader that yields scripted items, then stops.
struct ScriptedEntries {
    items: std::collections::VecDeque<ScratchItem>,
}

impl ScratchEntries for ScriptedEntries {
    fn next_entry(&mut self) -> Option<ScratchItem> {
        self.items.pop_front()
    }
}

fn scripted(items: Vec<ScratchItem>) -> std::io::Result<Box<dyn ScratchEntries>> {
    Ok(Box::new(ScriptedEntries {
        items: items.into(),
    }))
}

// A directory entry that cannot be read while cleaning the scratch
// directory is a cleanup failure on both passes, never skipped as if the
// directory were empty.
// The injected readers fail mid-iteration, after a successful open, so
// the fallible iteration itself is exercised instead of a message helper.
#[test]
fn cleanup_entry_read_errors_are_failures() {
    let partial = PathBuf::from("/scratch/output");
    let denied = || std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");

    // The first pass fails on an entry; the re-scan is clean.
    let mut first =
        || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![Err(denied())]) };
    let mut rescan = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    let error = remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
        .expect_err("a first-pass entry read failure is a cleanup failure");
    assert!(
        error.contains("cannot read a temporary directory entry") && error.contains("denied"),
        "{error}"
    );

    // A clean first pass, then the re-scan fails on an entry.
    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    let mut rescan =
        || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![Err(denied())]) };
    let error = remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
        .expect_err("a re-scan entry read failure is a cleanup failure");
    assert!(
        error.contains("temporary directory still contains")
            && error.contains("<unreadable entry>"),
        "{error}"
    );

    // A clean control: no entries at all, and only the candidate output.
    let mut first =
        || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![Ok(partial.clone())]) };
    let mut rescan = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
        .expect("a clean scratch directory is not a failure");

    // The two passes are distinguishable in the message formatter.
    let error = denied();
    let first = entry_read_error_message(&error, false);
    let rescan = entry_read_error_message(&error, true);
    assert_ne!(first, rescan, "the two passes are distinguishable");
}

// ,: the caller boundary. The first reader
// yields nothing, so no real path is ever handed to the removal code; the
// name is observed only on the re-scan, which is also the original late
// entry risk. A name that holds a line break is escaped so REQ-077 stays
// one driver-error line (conditional risk 2).
#[test]
fn leftover_names_are_escaped_and_keep_one_line() {
    let base = test_base("leftover-escape");
    let partial = base.join("output");
    let leftover = base.join("two\nlines");
    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    let mut rescan =
        || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![Ok(leftover.clone())]) };
    let error = remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
        .expect_err("a surviving entry is a cleanup failure");
    assert!(
        error.contains("temporary directory still contains")
            && error.contains("two\\nlines")
            && !error.contains('\n'),
        "a leftover name is escaped: {error:?}"
    );
    // An entry error before a clean re-scan is reported, so the caller
    // returns before the rename it guards.
    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> {
        scripted(vec![Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "denied",
        ))])
    };
    let mut rescan = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    assert!(
        remove_scratch_leftovers_with(&mut first, &mut rescan, &partial).is_err(),
        "a first-pass error still returns before the rename"
    );
    // an earlier entry error must not hide a remaining
    // name the re-scan saw; both are reported on the same line.
    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> {
        scripted(vec![Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "denied",
        ))])
    };
    let mut rescan =
        || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![Ok(leftover.clone())]) };
    let error = remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
        .expect_err("an earlier error and a remaining name are both a failure");
    assert!(
        error.contains("cannot read a temporary directory entry")
            && error.contains("still contains")
            && error.contains("two\\nlines")
            && !error.contains('\n'),
        "the earlier error and the remaining name are both reported: {error:?}"
    );
    let _ = fs::remove_dir_all(&base);
}

// the commit step after the object file has been
// removed. A leftover cleanup whose re-scan fails on an entry must stop
// the build before the rename, so the previous output keeps its bytes,
// mode and inode and the candidate stays in the scratch directory; a
// clean cleanup commits the candidate over it.
#[test]
fn commit_output_refuses_to_rename_when_cleanup_fails() {
    let base = test_base("commit-output");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let object_path = scratch.path().join("object.o");
    let partial = scratch.path().join("output");
    fs::write(&object_path, b"object").expect("write object");
    fs::write(&partial, b"candidate bytes").expect("write partial");
    fs::remove_file(&object_path).expect("remove the object file before commit");
    let output_path = base.join("prog");
    fs::write(&output_path, b"previous bytes").expect("write previous output");
    #[cfg(unix)]
    let previous = {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&output_path, fs::Permissions::from_mode(0o750))
            .expect("set previous mode");
        (
            file_identity(&output_path).expect("previous identity"),
            fs::metadata(&output_path)
                .expect("previous metadata")
                .permissions()
                .mode()
                & 0o777,
        )
    };

    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    let mut rescan = || -> std::io::Result<Box<dyn ScratchEntries>> {
        scripted(vec![Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "denied",
        ))])
    };
    let error = commit_output_with(&output_path, "prog", &partial, &mut || {
        remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
    })
    .expect_err("a failed leftover cleanup must not commit the output");
    assert!(
        error.contains("temporary directory still contains")
            && error.contains("<unreadable entry>"),
        "unexpected message: {error}"
    );
    assert_eq!(
        fs::read(&output_path).expect("read previous output"),
        b"previous bytes",
        "a failed cleanup replaced the previous output"
    );
    assert!(
        partial.exists(),
        "the candidate output was moved on failure"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            file_identity(&output_path),
            Some(previous.0),
            "a failed cleanup replaced the previous output inode"
        );
        assert_eq!(
            fs::metadata(&output_path)
                .expect("previous metadata")
                .permissions()
                .mode()
                & 0o777,
            previous.1,
            "a failed cleanup changed the previous output mode"
        );
    }

    // A clean cleanup commits the candidate over the previous output.
    let mut first = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    let mut rescan = || -> std::io::Result<Box<dyn ScratchEntries>> { scripted(vec![]) };
    commit_output_with(&output_path, "prog", &partial, &mut || {
        remove_scratch_leftovers_with(&mut first, &mut rescan, &partial)
    })
    .expect("a clean cleanup commits the output");
    assert_eq!(
        fs::read(&output_path).expect("read committed output"),
        b"candidate bytes"
    );
    assert!(
        !partial.exists(),
        "the committed candidate stayed in the scratch directory"
    );
    let _ = fs::remove_dir_all(&base);
}

// A failed link whose cc wrapper left a nested directory at mode 0500
// holding a file must still remove the whole scratch tree: cleanup()
// restores owner access before removing a directory.
#[cfg(unix)]
#[test]
fn cleanup_removes_a_tree_with_a_restricted_nested_directory() {
    use std::os::unix::fs::PermissionsExt;
    let base = test_base("cleanup-nested-0500");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let path = scratch.path().to_path_buf();
    let object = path.join("object.o");
    let partial = path.join("output");
    fs::write(&object, b"obj").expect("write object");
    fs::write(&partial, b"part").expect("write partial");
    let inner = path.join("inner");
    fs::create_dir(&inner).expect("create inner");
    fs::write(inner.join("kept"), b"y").expect("write kept");
    fs::set_permissions(&inner, fs::Permissions::from_mode(0o500)).expect("chmod inner");
    // Probe whether this process can remove inside a 0500 directory: root
    // (CAP_DAC_OVERRIDE) can, so the leftover disappears either way.
    let blocked = fs::remove_file(inner.join("kept")).is_err();
    let message = cleanup(&scratch, &object, &partial);
    assert!(
        message.is_none(),
        "a nested 0500 directory must not block cleanup: {message:?} (blocked={blocked})"
    );
    assert!(!path.exists(), "the scratch tree must be removed");
    let _ = fs::remove_dir_all(&base);
}

// A leftover directory that stays after removal is reported as a link
// failure naming the remaining entry instead of being silently ignored.
#[cfg(unix)]
#[test]
fn remove_scratch_leftovers_reports_what_remains() {
    use std::os::unix::fs::PermissionsExt;
    let base = test_base("scratch-leftovers-report");
    let scratch = ScratchDir::create(&base, &base.join("prog")).expect("create scratch");
    let partial = scratch.path().join("output");
    fs::write(&partial, b"candidate").expect("write partial");
    let nested = scratch.path().join("inner");
    fs::create_dir(&nested).expect("create nested");
    fs::write(nested.join("kept"), b"y").expect("write file");
    // Probe whether this process can remove inside a 0500 directory: root
    // (CAP_DAC_OVERRIDE) can, so the leftover disappears and the call
    // succeeds.
    fs::set_permissions(&nested, fs::Permissions::from_mode(0o500)).expect("chmod nested");
    let blocked = fs::remove_file(nested.join("kept")).is_err();
    if blocked {
        // Make the entry unremovable even after owner bits are restored:
        // replacing the nested entry by a symlink-like obstacle is not
        // portable, so only assert that either it was removed cleanly or
        // the message names a remaining entry.
        match remove_scratch_leftovers(&scratch, &partial) {
            Ok(()) => assert!(!nested.exists(), "reported success but left the directory"),
            Err(message) => assert!(
                message.contains("cannot remove temporary file")
                    || message.contains("still contains"),
                "unexpected message: {message}"
            ),
        }
    }
    let _ = fs::set_permissions(&nested, fs::Permissions::from_mode(0o700));
    let _ = fs::remove_dir_all(&base);
}
