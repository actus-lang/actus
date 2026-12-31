//! Integrity checksums of packages: sha256, written as `sha256:<hex>`.
//!
//! Every checksum that `Actus.lock`, a package archive record or `actus
//! publish` carries is produced here, so that the form is defined once.

use sha2::{Digest, Sha256};

/// The prefix that names the algorithm in every written checksum.
pub const CHECKSUM_PREFIX: &str = "sha256:";

const HEX_LENGTH: usize = 64;

/// The sha256 checksum of `bytes` in the written form `sha256:<64 lower-case
/// hex digits>`.
///
/// REQ-PKG-0001
pub fn sha256_checksum(bytes: &[u8]) -> String {
    let mut hasher = ChecksumHasher::new();
    hasher.update(bytes);
    hasher.finish()
}

/// Whether `text` is a checksum in the written form `sha256:<64 lower-case
/// hex digits>`.
///
/// REQ-PKG-0001
pub fn is_sha256_checksum(text: &str) -> bool {
    text.strip_prefix(CHECKSUM_PREFIX).is_some_and(|hex| {
        hex.len() == HEX_LENGTH && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// A sha256 computation over several parts of input.
pub struct ChecksumHasher {
    hasher: Sha256,
}

impl ChecksumHasher {
    pub fn new() -> Self {
        Self { hasher: Sha256::new() }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.hasher.update(bytes);
    }

    /// The checksum of everything given to `update`, in the written form.
    ///
    /// REQ-PKG-0001
    pub fn finish(self) -> String {
        let digest = self.hasher.finalize();
        let mut text = String::with_capacity(CHECKSUM_PREFIX.len() + HEX_LENGTH);
        text.push_str(CHECKSUM_PREFIX);
        for byte in digest.as_slice() {
            text.push_str(&format!("{byte:02x}"));
        }
        text
    }
}

impl Default for ChecksumHasher {
    fn default() -> Self {
        Self::new()
    }
}
