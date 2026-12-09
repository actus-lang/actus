//! The directory the tools may read below.
//!
//! The server's root is the directory of `--root` or the one it was started
//! in, canonical (REQ-CLI-0024). Every path a call names (the `path` of a tool
//! and each unsaved file) is resolved against the root, canonicalized so that
//! `..` and symbolic links are followed, and must lie inside the root
//! afterwards. A path that does not is
//! refused before anything is read or analyzed for that call. Resolving only
//! asks the file system where a path leads; it reads no file content.

use std::io;
use std::path::{Component, Path, PathBuf};

/// Why a path is refused. The message names the path as the client wrote it
/// and the root.
#[derive(Debug, Eq, PartialEq)]
pub(in crate::mcp) struct Refusal(pub(in crate::mcp) String);

/// The canonical root and the rules that keep paths inside it.
#[derive(Debug)]
pub(crate) struct Confinement {
    root: PathBuf,
}

impl Confinement {
    /// The confinement to `root`, which must be a directory that exists.
    pub(crate) fn new(root: &Path) -> io::Result<Self> {
        Ok(Self { root: std::fs::canonicalize(root)? })
    }

    /// The canonical path of `given`, which must exist and lie inside the
    /// root. A relative path is relative to the root.
    pub(in crate::mcp) fn existing(&self, given: &str) -> Result<PathBuf, Refusal> {
        // A trailing separator names a directory. Platforms disagree on how
        // they resolve `file/`, so the rule is checked here, the same way on
        // every platform.
        let names_directory = given.ends_with(std::path::is_separator);
        let without_separator: PathBuf = Path::new(given).components().collect();
        let joined = self.root.join(without_separator);
        match std::fs::canonicalize(&joined) {
            Ok(canonical) if canonical.starts_with(&self.root) => {
                if names_directory && !canonical.is_dir() {
                    Err(Refusal(format!("`{given}` ends with a separator, but it is a file")))
                } else {
                    Ok(canonical)
                }
            }
            Ok(_) => Err(self.outside(given)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if self.lexically_inside(&joined) {
                    Err(Refusal(format!("`{given}` does not exist")))
                } else {
                    Err(self.outside(given))
                }
            }
            Err(error) => Err(Refusal(format!("cannot resolve `{given}`: {error}"))),
        }
    }

    /// The path of an unsaved file: the canonical path of the file when it
    /// exists, else the canonical path of its directory joined with its name.
    /// Either way the result lies inside the root. A name that is a symbolic
    /// link with no target is refused: it cannot be shown to stay inside.
    pub(in crate::mcp) fn unsaved_file(&self, given: &str) -> Result<PathBuf, Refusal> {
        let joined = self.root.join(given);
        if let Ok(canonical) = std::fs::canonicalize(&joined) {
            return if canonical.starts_with(&self.root) {
                Ok(canonical)
            } else {
                Err(self.outside(given))
            };
        }
        let (Some(parent), Some(name)) = (joined.parent(), joined.file_name()) else {
            return Err(Refusal(format!("`{given}` does not name a file")));
        };
        if joined.symlink_metadata().is_ok() {
            return Err(self.outside(given));
        }
        let parent = self.existing_parent(parent, given)?;
        Ok(parent.join(name))
    }

    fn existing_parent(&self, parent: &Path, given: &str) -> Result<PathBuf, Refusal> {
        match std::fs::canonicalize(parent) {
            Ok(canonical) if canonical.starts_with(&self.root) => Ok(canonical),
            Ok(_) => Err(self.outside(given)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if self.lexically_inside(parent) {
                    Err(Refusal(format!("the directory of `{given}` does not exist")))
                } else {
                    Err(self.outside(given))
                }
            }
            Err(error) => Err(Refusal(format!("cannot resolve `{given}`: {error}"))),
        }
    }

    /// Whether `path`, with its `.` and `..` resolved by text alone, lies
    /// inside the root. It is used only to choose between two refusals for a
    /// path that does not exist.
    fn lexically_inside(&self, path: &Path) -> bool {
        let mut resolved = PathBuf::new();
        for component in path.components() {
            match component {
                Component::ParentDir => {
                    resolved.pop();
                }
                Component::CurDir => {}
                other => resolved.push(other.as_os_str()),
            }
        }
        resolved.starts_with(&self.root)
    }

    fn outside(&self, given: &str) -> Refusal {
        Refusal(format!(
            "`{given}` is outside the server root `{}`; paths must stay inside it",
            self.root.display()
        ))
    }
}
