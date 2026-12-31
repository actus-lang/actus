use std::collections::BTreeSet;
use std::path::Path;

use crate::packages::archive::verify_archive_checksum;
use crate::packages::integrity::is_sha256_checksum;

use super::RegistryError;

#[derive(Clone, Debug, Default)]
pub struct TrustPolicy {
    trusted_checksums: BTreeSet<String>,
    require_trusted_checksum: bool,
}

impl TrustPolicy {
    pub fn integrity_only() -> Self {
        Self::default()
    }

    pub fn trusted_checksums(checksums: impl IntoIterator<Item = String>) -> Self {
        Self { trusted_checksums: checksums.into_iter().collect(), require_trusted_checksum: true }
    }

    /// Accepts an archive only when `checksum` is a sha256 checksum of the
    /// written form and equals the checksum of the archive's bytes.
    ///
    /// REQ-PKG-0001
    pub fn verify_archive(&self, archive: &Path, checksum: &str) -> Result<(), RegistryError> {
        if checksum.is_empty() {
            return Err(RegistryError("TrustPolicy: package checksum is required".to_owned()));
        }
        if !is_sha256_checksum(checksum) {
            return Err(RegistryError(format!(
                "TrustPolicy: package checksum `{checksum}` is not of the form `sha256:<64 hex digits>`"
            )));
        }
        verify_archive_checksum(archive, checksum)
            .map_err(|error| RegistryError(format!("TrustPolicy: {error}")))?;
        if self.require_trusted_checksum && !self.trusted_checksums.contains(checksum) {
            return Err(RegistryError(format!(
                "TrustPolicy: checksum `{checksum}` is not trusted"
            )));
        }
        Ok(())
    }
}
