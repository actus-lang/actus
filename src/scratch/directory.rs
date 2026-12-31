use std::fs;
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::interruption::owned;

/// How many names are tried before a directory of its own cannot be made.
const NAMES: usize = 128;
/// How often a tree is removed again, and the time between two attempts: a process that has just
/// ended may hold a file for a moment.
const REMOVALS: usize = 50;
const BETWEEN_REMOVALS: Duration = Duration::from_millis(10);

/// A directory that one process makes, uses alone and removes. What is written into it goes with
/// it when the value is dropped, when the command ends and when a signal ends the command.
///
/// REQ-CLI-0035
#[must_use]
#[derive(Debug)]
pub(crate) struct ScratchDirectory {
    path: PathBuf,
}

impl ScratchDirectory {
    /// A new directory in the temporary directory of the system.
    pub(crate) fn new(label: &str) -> io::Result<Self> {
        Self::next_to(&std::env::temp_dir(), label)
    }

    /// A new directory in `parent`, on the file system of a file that is moved into place.
    ///
    /// An entry that has the name already, of whatever kind, belongs to somebody else: the next
    /// name is taken, so what a killed process left can never reach a later run.
    pub(crate) fn next_to(parent: &Path, label: &str) -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut live = owned();
        let mut taken = None;
        for _ in 0..NAMES {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!("{label}-{}-{number}", std::process::id()));
            match create_private(&path) {
                Ok(()) => {
                    live.directories.push(path.clone());
                    return Ok(Self { path });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => taken = Some(error),
                Err(error) => return Err(refused(parent, &error)),
            }
        }
        Err(refused(parent, &taken.expect("a name was tried")))
    }

    /// Gives the directory away: it stays when the command ends.
    pub(crate) fn keep(self) -> PathBuf {
        let path = self.path.clone();
        disown(&path);
        std::mem::forget(self);
        path
    }

    /// Removes the directory and says when it cannot be removed.
    pub(crate) fn remove(self) -> io::Result<()> {
        let removed = remove_tree(&self.path);
        disown(&self.path);
        std::mem::forget(self);
        removed
    }
}

impl Deref for ScratchDirectory {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDirectory {
    fn drop(&mut self) {
        let _ = remove_tree(&self.path);
        disown(&self.path);
    }
}

fn disown(path: &Path) {
    owned().directories.retain(|live| live != path);
}

fn refused(parent: &Path, error: &io::Error) -> io::Error {
    let message = format!("cannot create a directory in `{}`: {error}", parent.display());
    io::Error::new(error.kind(), message)
}

/// Creates a directory that only the user can read.
fn create_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    }
    #[cfg(not(unix))]
    fs::DirBuilder::new().create(path)
}

/// Removes `path` and everything in it, also what is in a directory without write access. A tree
/// that is not there is removed already.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) if attempt == REMOVALS => return Err(error),
            Err(_) => open_directories(path),
        }
        if attempt > 1 {
            std::thread::sleep(BETWEEN_REMOVALS);
        }
        attempt += 1;
    }
}

/// Gives the owner access to every directory of the tree. A link is not followed.
#[cfg(unix)]
fn open_directories(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let Ok(metadata) = fs::symlink_metadata(path) else { return };
    if !metadata.is_dir() {
        return;
    }
    let mode = metadata.permissions().mode() | 0o700;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        open_directories(&entry.path());
    }
}

#[cfg(not(unix))]
fn open_directories(_path: &Path) {}

/// The directory that `path` lies in; a bare file name lies in the working directory.
pub(crate) fn directory_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}
