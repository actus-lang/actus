//! Reads the deterministic tar of `packages::archive::create_package_archive`: ustar
//! blocks of regular files, a name of at most 100 bytes, and two zero blocks at
//! the end. Anything else is rejected, and nothing is written unless the whole
//! archive is valid.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const BLOCK_SIZE: usize = 512;
const NAME_FIELD: std::ops::Range<usize> = 0..100;
const SIZE_FIELD: std::ops::Range<usize> = 124..136;
const CHECKSUM_FIELD: std::ops::Range<usize> = 148..156;
const MAGIC_FIELD: std::ops::Range<usize> = 257..262;
const PREFIX_FIELD: std::ops::Range<usize> = 345..500;
const TYPE_FLAG: usize = 156;

/// The limits of one extraction.
///
/// REQ-PKG-0028
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtractLimits {
    /// The most bytes of file content in the archive.
    pub maximum_total_bytes: u64,
    /// The most entries in the archive.
    pub maximum_entries: usize,
}

impl Default for ExtractLimits {
    fn default() -> Self {
        Self { maximum_total_bytes: 64 * 1024 * 1024, maximum_entries: 10_000 }
    }
}

/// One validated file of an archive.
struct ArchiveFile<'a> {
    path: String,
    content: &'a [u8],
}

/// Extracts `archive` into `destination` and returns the relative paths of the
/// files, in archive order. An entry that is not a regular file with a safe
/// relative UTF-8 path, a path that repeats, an archive that is cut short or
/// is over `limits` is an error that names the entry; in that case nothing is
/// written.
///
/// REQ-PKG-0028
pub fn extract_archive(
    archive: &[u8],
    destination: &Path,
    limits: &ExtractLimits,
) -> Result<Vec<String>, String> {
    let files = read_files(archive, limits)?;
    for file in &files {
        let target = destination.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("cannot create the directory of `{}`: {error}", file.path)
            })?;
        }
        fs::write(&target, file.content)
            .map_err(|error| format!("cannot write `{}`: {error}", file.path))?;
    }
    Ok(files.into_iter().map(|file| file.path).collect())
}

fn read_files<'a>(
    archive: &'a [u8],
    limits: &ExtractLimits,
) -> Result<Vec<ArchiveFile<'a>>, String> {
    let mut files: Vec<ArchiveFile<'a>> = Vec::new();
    let mut seen = Seen::default();
    let mut total = 0_u64;
    let mut offset = 0;
    loop {
        let Some(header) = archive.get(offset..offset + BLOCK_SIZE) else {
            return Err("the archive ends without its end-of-archive block".to_owned());
        };
        if header.iter().all(|byte| *byte == 0) {
            return finish(&archive[offset..], files);
        }
        let name = entry_name(header)?;
        check_header(header, &name)?;
        let size = entry_size(header, &name)?;
        total = total.saturating_add(size);
        if total > limits.maximum_total_bytes || files.len() >= limits.maximum_entries {
            return Err(format!("entry `{name}`: the archive is over its size limit"));
        }
        seen.add(&name)?;
        let start = offset + BLOCK_SIZE;
        let content = usize::try_from(size)
            .ok()
            .and_then(|size| archive.get(start..start.checked_add(size)?))
            .ok_or_else(|| format!("entry `{name}`: the archive ends inside its content"))?;
        files.push(ArchiveFile { path: name, content });
        offset = start + content.len().div_ceil(BLOCK_SIZE) * BLOCK_SIZE;
    }
}

/// After the first zero block only zero bytes may follow.
fn finish<'a>(rest: &[u8], files: Vec<ArchiveFile<'a>>) -> Result<Vec<ArchiveFile<'a>>, String> {
    if rest.iter().any(|byte| *byte != 0) {
        return Err("the archive has data after its end-of-archive block".to_owned());
    }
    Ok(files)
}

fn entry_name(header: &[u8]) -> Result<String, String> {
    let field = &header[NAME_FIELD];
    let length = field.iter().position(|byte| *byte == 0).unwrap_or(field.len());
    let raw = &field[..length];
    let name = std::str::from_utf8(raw)
        .map_err(|_| format!("entry `{}`: the name is not UTF-8", String::from_utf8_lossy(raw)))?;
    check_name(name).map_err(|problem| format!("entry `{name}`: {problem}"))?;
    Ok(name.to_owned())
}

/// REQ-PKG-0028
fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("the name is empty");
    }
    if name.starts_with('/') {
        return Err("the path is absolute");
    }
    if name.contains('\\') {
        return Err("the path holds a backslash");
    }
    for component in name.split('/') {
        match component {
            "" => return Err("the path has an empty component"),
            "." => return Err("the path has a `.` component"),
            ".." => return Err("the path has a `..` component, which leaves the package"),
            _ if component.contains(':') => return Err("the path holds a `:`"),
            _ => {}
        }
    }
    Ok(())
}

/// The checksum, the format and the kind of an entry: only a regular file of a
/// ustar archive is accepted.
///
/// REQ-PKG-0028
fn check_header(header: &[u8], name: &str) -> Result<(), String> {
    let stored = parse_octal(&header[CHECKSUM_FIELD])
        .ok_or_else(|| format!("entry `{name}`: the header checksum is not a number"))?;
    let mut computed = 0_u64;
    for (index, byte) in header.iter().enumerate() {
        computed += u64::from(if CHECKSUM_FIELD.contains(&index) { b' ' } else { *byte });
    }
    if stored != computed {
        return Err(format!("entry `{name}`: the header checksum does not match"));
    }
    if &header[MAGIC_FIELD] != b"ustar" {
        return Err(format!("entry `{name}`: the entry is not in ustar format"));
    }
    if header[PREFIX_FIELD].iter().any(|byte| *byte != 0) {
        return Err(format!("entry `{name}`: a name prefix is not supported"));
    }
    match header[TYPE_FLAG] {
        b'0' | 0 => Ok(()),
        b'1' => Err(format!("entry `{name}`: a hard link is not allowed")),
        b'2' => Err(format!("entry `{name}`: a symbolic link is not allowed")),
        b'3' | b'4' => Err(format!("entry `{name}`: a device is not allowed")),
        b'5' => Err(format!("entry `{name}`: a directory entry is not allowed")),
        b'6' => Err(format!("entry `{name}`: a named pipe is not allowed")),
        other => {
            Err(format!("entry `{name}`: the entry type `{}` is not allowed", char::from(other)))
        }
    }
}

fn entry_size(header: &[u8], name: &str) -> Result<u64, String> {
    parse_octal(&header[SIZE_FIELD])
        .ok_or_else(|| format!("entry `{name}`: the size is not a number"))
}

/// An octal number padded with NUL or spaces; `None` when it is anything else.
fn parse_octal(field: &[u8]) -> Option<u64> {
    let trimmed = field
        .iter()
        .copied()
        .skip_while(|byte| *byte == b' ' || *byte == 0)
        .take_while(|byte| *byte != b' ' && *byte != 0)
        .collect::<Vec<_>>();
    if trimmed.is_empty() {
        return Some(0);
    }
    let text = std::str::from_utf8(&trimmed).ok()?;
    u64::from_str_radix(text, 8).ok()
}

/// The paths seen so far, by lower-case name so that two names that differ
/// only in case, which one file system treats as one file, are a repeat. A path
/// may not be a file and the directory of another file.
#[derive(Default)]
struct Seen {
    files: BTreeSet<String>,
    directories: BTreeSet<String>,
}

impl Seen {
    fn add(&mut self, name: &str) -> Result<(), String> {
        let key = name.to_ascii_lowercase();
        if self.files.contains(&key) {
            return Err(format!("entry `{name}`: the path appears twice"));
        }
        if self.directories.contains(&key) {
            return Err(format!("entry `{name}`: the path is the directory of another entry"));
        }
        let mut prefix = String::new();
        let components = key.split('/').collect::<Vec<_>>();
        for component in &components[..components.len() - 1] {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(component);
            if self.files.contains(&prefix) {
                return Err(format!(
                    "entry `{name}`: a file of that name is already a parent path"
                ));
            }
            self.directories.insert(prefix.clone());
        }
        self.files.insert(key);
        Ok(())
    }
}
