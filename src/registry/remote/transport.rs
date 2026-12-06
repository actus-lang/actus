use std::fs;
use std::io::Read;
use std::path::PathBuf;

use super::https::HttpsTransport;

/// The most bytes of one registry file a transport returns. Index files are a
/// few kilobytes; a larger answer is not an index.
pub(super) const MAXIMUM_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Why a file could not be fetched.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FetchError {
    /// The registry does not serve the file.
    NotFound,
    /// The file could not be read, for the reason given.
    Failed(String),
}

/// Fetches the bytes of one file of a registry by its URL.
///
/// REQ-PKG-0013
pub trait RegistryTransport: Send + Sync {
    /// Returns the content of the file at `url`.
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

/// Reads `file://` URLs from the file system.
///
/// REQ-PKG-0013
#[derive(Clone, Copy, Debug, Default)]
pub struct FileTransport;

impl RegistryTransport for FileTransport {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let path = file_path(url).ok_or_else(|| FetchError::Failed("not a file URL".to_owned()))?;
        // A directory is not a file of the registry. It is checked before opening,
        // because Windows refuses to open a directory (access denied) where Unix opens it.
        if path.is_dir() {
            return Err(FetchError::NotFound);
        }
        let file = fs::File::open(&path).map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => FetchError::NotFound,
            _ => FetchError::Failed(error.to_string()),
        })?;
        let mut bytes = Vec::new();
        file.take(MAXIMUM_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| FetchError::Failed(error.to_string()))?;
        if bytes.len() as u64 > MAXIMUM_FILE_BYTES {
            return Err(FetchError::Failed(format!("larger than {MAXIMUM_FILE_BYTES} bytes")));
        }
        Ok(bytes)
    }
}

/// The path a `file://` URL names. `%XX` escapes are decoded, and on a
/// drive-letter path (`file:///C:/registry`) the slash before the letter is
/// dropped.
fn file_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let escaped = bytes
            .get(index + 1..index + 3)
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match (bytes[index], escaped) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                index += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    let text = String::from_utf8(decoded).ok()?;
    let drive_path = text.as_bytes();
    let has_drive = drive_path.len() >= 3
        && drive_path[0] == b'/'
        && drive_path[1].is_ascii_alphabetic()
        && drive_path[2] == b':';
    Some(PathBuf::from(if has_drive { &text[1..] } else { &text }))
}

/// The transport that reads URLs of the scheme of `base_url`: `file://` or
/// `https://`. `None` for any other scheme.
///
/// REQ-PKG-0013
pub(super) fn transport_for(base_url: &str) -> Option<Box<dyn RegistryTransport>> {
    if base_url.starts_with("file://") {
        Some(Box::new(FileTransport))
    } else if base_url.starts_with("https://") {
        Some(Box::new(HttpsTransport::new()))
    } else {
        None
    }
}
