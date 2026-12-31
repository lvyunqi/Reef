//! ELF output validation for the linker.
//!
//! Verifies that a partially written file produced by the system linker
//! is a well-formed executable or shared object for this target before
//! the linker commits it over the requested output path.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const ELF64_HEADER_SIZE: usize = 64;
/// The size of an `Elf64_Phdr`, one ELF64 program header.
pub(crate) const ELF64_PROGRAM_HEADER_SIZE: usize = 56;
/// `ET_EXEC`: a non-PIE executable.
pub(crate) const ET_EXEC: u16 = 2;
/// `ET_DYN`: a position-independent executable (PIE) or shared object.
pub(crate) const ET_DYN: u16 = 3;
/// `PT_LOAD`: a loadable segment.
pub(crate) const PT_LOAD: u32 = 1;
/// `PT_INTERP`: the dynamic loader path that Linux reads from the file.
pub(crate) const PT_INTERP: u32 = 3;
/// `PF_X`: the segment is executable.
pub(crate) const PF_X: u32 = 1;
/// The largest program header table Linux accepts, in bytes: the loader
/// refuses a table longer than 65536 bytes (both Linux 6.12 and 6.18 keep
/// the check).
pub(crate) const MAX_PROGRAM_HEADER_TABLE_SIZE: u64 = 65536;
/// The largest `PT_INTERP` segment Linux accepts, in bytes: the path is read
/// into a `PATH_MAX` buffer, and a segment shorter than 2 bytes has no room
/// for a path and its NUL terminator.
pub(crate) const MAX_INTERPRETER_SIZE: u64 = 4096;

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
pub(crate) fn check_linked(partial: &Path) -> Result<(), String> {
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
pub(crate) fn open_linked_output(
    partial: &Path,
    metadata: &fs::Metadata,
) -> Result<fs::File, String> {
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
pub(crate) struct ElfLayout {
    pub(crate) entry: u64,
    pub(crate) table_offset: u64,
    pub(crate) table_len: usize,
    pub(crate) entries: u16,
}

/// Validates the 64-bit little-endian x86-64 ELF header and returns the
/// program header table's location and the entry point.
pub(crate) fn check_elf_header(header: &[u8], file_len: u64) -> Result<ElfLayout, String> {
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
pub(crate) struct SegmentSeen {
    pub(crate) has_loadable_segment: bool,
    pub(crate) entry_is_mapped: bool,
}

/// Validates one ELF program header and updates the seen flags.
pub(crate) fn check_program_header(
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
pub(crate) fn check_loadable_segment(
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
pub(crate) fn check_interpreter_segment(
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
pub(crate) fn read_at(file: &mut fs::File, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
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
