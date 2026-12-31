use std::fs;
use std::path::{Path, PathBuf};

use crate::packages::integrity::sha256_checksum;

const BLOCK_SIZE: usize = 512;
const FILE_MODE: u32 = 0o644;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageArchive {
    pub path: PathBuf,
    pub checksum: String,
    pub files: Vec<String>,
}

#[derive(Debug)]
pub struct ArchiveError(pub String);

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ArchiveError {}

/// Writes the deterministic archive of a package and returns its sha256
/// checksum. The archive holds `Actus.toml`, the source root tree (`src` unless
/// the manifest names another `source_root`, module tests included) and the
/// files at the package root whose names start with `README` or `LICENSE`;
/// nothing else is archived.
///
/// REQ-PKG-0001, REQ-PKG-0067
pub fn create_package_archive(root: &Path, output: &Path) -> Result<PackageArchive, ArchiveError> {
    let mut files = Vec::new();
    collect_package_files(root, output, &mut files)?;
    files.sort_by(|left, right| left.0.cmp(&right.0));
    let mut archive = Vec::new();
    for (relative, path) in &files {
        append_file(&mut archive, relative, path)?;
    }
    archive.resize(archive.len() + BLOCK_SIZE * 2, 0);
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| ArchiveError(format!("cannot create archive directory: {error}")))?;
    }
    fs::write(output, &archive)
        .map_err(|error| ArchiveError(format!("cannot write `{}`: {error}", output.display())))?;
    Ok(PackageArchive {
        path: output.to_owned(),
        checksum: sha256_checksum(&archive),
        files: files.into_iter().map(|(relative, _)| relative).collect(),
    })
}

/// The package-relative paths (with `/` separators, sorted) that
/// [`create_package_archive`] would archive for the package in `root`.
///
/// REQ-PKG-0067, REQ-PKG-0076
pub fn archived_files(root: &Path) -> Result<Vec<String>, ArchiveError> {
    let mut files = Vec::new();
    collect_package_files(root, Path::new(""), &mut files)?;
    let mut names: Vec<String> = files.into_iter().map(|(relative, _)| relative).collect();
    names.sort();
    Ok(names)
}

/// The source root named by `[package] source_root` of the manifest in `root`,
/// `src` when the manifest names none or cannot be read.
fn source_root_name(root: &Path) -> String {
    fs::read_to_string(root.join("Actus.toml"))
        .ok()
        .and_then(|text| text.parse::<toml::Table>().ok())
        .and_then(|table| table.get("package")?.get("source_root")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "src".to_owned())
}

/// The files the archive holds: the manifest, the `README*` and `LICENSE*`
/// files of the package root and the source root tree.
fn collect_package_files(
    root: &Path,
    output: &Path,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<(), ArchiveError> {
    let entries = fs::read_dir(root)
        .map_err(|error| ArchiveError(format!("cannot inspect `{}`: {error}", root.display())))?;
    for entry in entries {
        let path = entry.map_err(|error| ArchiveError(error.to_string()))?.path();
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let documented = name.starts_with("README") || name.starts_with("LICENSE");
        if path.is_file() && (name == "Actus.toml" || documented) && path != output {
            files.push((relative_path(root, &path)?, path));
        }
    }
    let source_root = root.join(source_root_name(root));
    if source_root.is_dir() {
        collect_files(root, &source_root, output, files)?;
    }
    Ok(())
}

/// Checks that the archive at `path` has the sha256 checksum `expected`.
///
/// REQ-PKG-0001
pub fn verify_archive_checksum(path: &Path, expected: &str) -> Result<(), ArchiveError> {
    let bytes = fs::read(path)
        .map_err(|error| ArchiveError(format!("cannot read `{}`: {error}", path.display())))?;
    let actual = sha256_checksum(&bytes);
    if actual != expected {
        return Err(ArchiveError(format!(
            "ArchiveChecksumMismatch: expected `{expected}`, found `{actual}`"
        )));
    }
    Ok(())
}

fn collect_files(
    root: &Path,
    directory: &Path,
    output: &Path,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<(), ArchiveError> {
    let entries = fs::read_dir(directory).map_err(|error| {
        ArchiveError(format!("cannot inspect `{}`: {error}", directory.display()))
    })?;
    for entry in entries {
        let path = entry.map_err(|error| ArchiveError(error.to_string()))?.path();
        if should_ignore(&path, output) {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, output, files)?;
        } else if path.is_file() {
            let relative = relative_path(root, &path)?;
            files.push((relative, path));
        }
    }
    Ok(())
}

fn should_ignore(path: &Path, output: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| matches!(name.to_str(), Some(".git" | "capsula" | "target")))
        || path == output
}

fn relative_path(root: &Path, path: &Path) -> Result<String, ArchiveError> {
    let relative = path.strip_prefix(root).map_err(|error| ArchiveError(error.to_string()))?;
    let normalized = relative.to_string_lossy().replace('\\', "/");
    if normalized.len() > 100 {
        return Err(ArchiveError(format!(
            "archive path `{normalized}` exceeds the deterministic tar name limit"
        )));
    }
    Ok(normalized)
}

fn append_file(archive: &mut Vec<u8>, relative: &str, path: &Path) -> Result<(), ArchiveError> {
    let contents = fs::read(path)
        .map_err(|error| ArchiveError(format!("cannot read `{}`: {error}", path.display())))?;
    let mut header = [0_u8; BLOCK_SIZE];
    write_text(&mut header[0..100], relative);
    write_octal(&mut header[100..108], FILE_MODE.into());
    write_octal(&mut header[108..116], 0);
    write_octal(&mut header[116..124], 0);
    write_octal(&mut header[124..136], contents.len() as u64);
    write_octal(&mut header[136..148], 0);
    header[156] = b'0';
    write_text(&mut header[257..263], "ustar\0");
    write_text(&mut header[263..265], "00");
    write_checksum(&mut header);
    archive.extend_from_slice(&header);
    archive.extend_from_slice(&contents);
    let padding = (BLOCK_SIZE - contents.len() % BLOCK_SIZE) % BLOCK_SIZE;
    archive.resize(archive.len() + padding, 0);
    Ok(())
}

fn write_text(field: &mut [u8], text: &str) {
    let bytes = text.as_bytes();
    field[..bytes.len()].copy_from_slice(bytes);
}

fn write_octal(field: &mut [u8], value: u64) {
    let width = field.len() - 1;
    let text = format!("{value:0width$o}", width = width);
    field[..width].copy_from_slice(text.as_bytes());
    field[width] = b' ';
}

fn write_checksum(header: &mut [u8; BLOCK_SIZE]) {
    header[148..156].fill(b' ');
    let checksum = header.iter().map(|byte| u32::from(*byte)).sum::<u32>();
    let text = format!("{checksum:06o}\0 ");
    header[148..156].copy_from_slice(text.as_bytes());
}
