//! The `file://` URL of a path, as a registry test fixture writes it.
//!
//! A path is turned into the URL the compiler reads (`file_path` of the registry
//! transport): on Unix `file:///tmp/registry`, on Windows `file:///C:/Users/runner/registry`
//! with forward slashes, so that it is also a valid TOML basic string. Characters
//! outside the unreserved set are `%XX`-escaped.

use std::path::Path;

/// The `file://` URL of `path`.
#[allow(dead_code)]
pub fn file_url(path: &Path) -> String {
    file_url_text(&path.to_string_lossy())
}

/// The `file://` URL of the path written as `text`, whichever platform wrote it.
#[allow(dead_code)]
pub fn file_url_text(text: &str) -> String {
    let slashed = text.replace('\\', "/");
    let rooted = if slashed.starts_with('/') { slashed } else { format!("/{slashed}") };
    let mut url = String::from("file://");
    for byte in rooted.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                url.push(char::from(byte));
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}
