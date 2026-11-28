use std::io;
use std::path::{Path, PathBuf};

use super::CompilationSession;

/// The one read path for `.act` source (ADR-0127): every read, existence check
/// and directory listing of the compiler goes through it, so an overlay is seen
/// as if it were the file. Without a session the disk is read directly.
impl CompilationSession {
    /// The text of `path`: its overlay when there is one, else the file.
    pub(crate) fn read_source(&self, path: &Path) -> io::Result<String> {
        match self.state.overlays.text(path) {
            Some(source) => Ok(source.to_owned()),
            None => std::fs::read_to_string(path),
        }
    }

    /// True for a file on disk and for an overlay, even when the disk has no
    /// such file.
    pub(crate) fn source_exists(&self, path: &Path) -> bool {
        self.state.overlays.text(path).is_some() || path.is_file()
    }

    /// The entries of `directory` on disk, plus the overlaid files directly in
    /// it, each once, in lexical order of their names. Overlaid files are
    /// spelled `directory/name`, like the entries read from disk.
    pub(crate) fn list_source_directory(&self, directory: &Path) -> io::Result<Vec<PathBuf>> {
        let mut entries = std::fs::read_dir(directory)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<io::Result<Vec<_>>>()?;
        for name in self.state.overlays.file_names_in(directory) {
            let path = directory.join(name);
            if !entries.contains(&path) {
                entries.push(path);
            }
        }
        entries.sort();
        Ok(entries)
    }
}

/// [`CompilationSession::read_source`], or the disk when there is no session.
pub(crate) fn read_source_file(
    session: Option<&CompilationSession>,
    path: &Path,
) -> io::Result<String> {
    session.map_or_else(|| std::fs::read_to_string(path), |session| session.read_source(path))
}

/// [`CompilationSession::source_exists`], or the disk when there is no session.
pub(crate) fn source_file_exists(session: Option<&CompilationSession>, path: &Path) -> bool {
    session.map_or_else(|| path.is_file(), |session| session.source_exists(path))
}

/// [`CompilationSession::list_source_directory`], or the disk when there is no
/// session.
pub(crate) fn list_source_directory(
    session: Option<&CompilationSession>,
    directory: &Path,
) -> io::Result<Vec<PathBuf>> {
    match session {
        Some(session) => session.list_source_directory(directory),
        None => {
            std::fs::read_dir(directory)?.map(|entry| entry.map(|entry| entry.path())).collect()
        }
    }
}
