use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::directory::{ScratchDirectory, directory_of};

/// Who may read and write a file that [`replace_file`] puts in place.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileAccess {
    /// What the system gives a new file.
    New,
    /// The user alone.
    UserOnly,
    /// Those who had access to the file that is replaced.
    AsBefore,
}

/// How many symbolic links lead from a name to a file at most, as on Linux.
const LINKS: usize = 40;

/// The file that whoever writes to `path` reaches: `path` itself or, when that is a symbolic link,
/// the file that the last link names. The file does not have to be there.
///
/// REQ-CLI-0039
pub(crate) fn named_file(path: &Path) -> io::Result<PathBuf> {
    let mut named = path.to_owned();
    for _ in 0..LINKS {
        if !named.is_symlink() {
            return Ok(named);
        }
        named = directory_of(&named).join(fs::read_link(&named)?);
    }
    Err(io::Error::other("its symbolic links lead to no file"))
}

/// Puts a file with `bytes` at `path`: a reader sees the file that was there or the new one,
/// never a part of one, and a failure leaves the file that was there.
///
/// REQ-CLI-0036
pub(crate) fn replace_file(path: &Path, bytes: &[u8], access: FileAccess) -> io::Result<()> {
    let scratch = ScratchDirectory::next_to(directory_of(path), ".actus-write")?;
    let made = scratch.join("file");
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if access == FileAccess::UserOnly {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&made)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if access == FileAccess::AsBefore {
        fs::set_permissions(&made, fs::metadata(path)?.permissions())?;
    }
    fs::rename(&made, path)
}
