use super::config::RegistryConfig;
use super::error::IndexError;
use super::https::HttpsTransport;
use super::index_entry::IndexEntry;
use super::transport::{FetchError, FileTransport, RegistryTransport, transport_for};
use crate::packages::identity::PackageName;

/// Reads the files of one registry: its `config.json` and the index file of a
/// package.
///
/// REQ-PKG-0012, REQ-PKG-0013
pub struct RegistryReader {
    base_url: String,
    transport: Box<dyn RegistryTransport>,
    archives: ArchiveRoute,
}

/// Which transport reads an archive.
enum ArchiveRoute {
    /// The transport of the reader, which a caller chose with
    /// [`RegistryReader::with_transport`].
    SameTransport,
    /// The transport of the scheme of the archive's own URL: `https://` is
    /// read through `https`, `file://` from the file system.
    SchemeOfUrl { https: Box<dyn RegistryTransport> },
}

impl RegistryReader {
    /// A reader of the registry at `base_url`, with the transport of its
    /// scheme: `file://` or `https://`.
    ///
    /// REQ-PKG-0013
    pub fn open(base_url: &str) -> Result<Self, IndexError> {
        let transport = transport_for(base_url).ok_or_else(|| {
            IndexError::new(base_url, "a registry base URL starts with `https://` or `file://`")
        })?;
        let mut reader = Self::with_transport(base_url, transport);
        reader.archives = ArchiveRoute::SchemeOfUrl { https: Box::new(HttpsTransport::new()) };
        Ok(reader)
    }

    /// Like [`RegistryReader::open`], with `https` as the transport of
    /// `https://` archives.
    #[cfg(test)]
    pub(super) fn open_with_https_archives(
        base_url: &str,
        https: Box<dyn RegistryTransport>,
    ) -> Result<Self, IndexError> {
        let mut reader = Self::open(base_url)?;
        reader.archives = ArchiveRoute::SchemeOfUrl { https };
        Ok(reader)
    }

    /// A reader that fetches through `transport`.
    pub fn with_transport(base_url: &str, transport: Box<dyn RegistryTransport>) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            transport,
            archives: ArchiveRoute::SameTransport,
        }
    }

    /// The URL of `config.json`.
    pub fn config_url(&self) -> String {
        format!("{}/config.json", self.base_url)
    }

    /// The URL of the index file of `package`: `index/<owner>/<name>`.
    ///
    /// REQ-PKG-0013
    pub fn index_url(&self, package: &PackageName) -> String {
        format!("{}/index/{}/{}", self.base_url, package.owner(), package.name())
    }

    /// The URL of the catalog `search.json` (ADR-0144 rule S3).
    ///
    /// REQ-CLI-0025
    pub fn search_url(&self) -> String {
        format!("{}/search.json", self.base_url)
    }

    /// The bytes of `search.json`. A registry without one is an error for which
    /// [`IndexError::is_missing`] is true; the catalog is read by
    /// `registry::catalog`.
    ///
    /// REQ-CLI-0025
    pub fn search_file(&self) -> Result<Vec<u8>, IndexError> {
        self.fetch(&self.search_url())
    }

    /// Reads `config.json`.
    ///
    /// REQ-PKG-0012
    pub fn config(&self) -> Result<RegistryConfig, IndexError> {
        let url = self.config_url();
        RegistryConfig::parse(&url, &self.fetch(&url)?)
    }

    /// Reads the index file of `package`: every version in file order. A
    /// package the registry does not serve is an error for which
    /// [`IndexError::is_missing`] is true.
    ///
    /// REQ-PKG-0013, REQ-PKG-0014, REQ-PKG-0016, REQ-PKG-0017
    pub fn versions(&self, package: &PackageName) -> Result<Vec<IndexEntry>, IndexError> {
        let url = self.index_url(package);
        let bytes = self.fetch(&url)?;
        let text = String::from_utf8(bytes)
            .map_err(|_| IndexError::new(&url, "the index file is not UTF-8 text"))?;
        parse_index(&url, package, &text)
    }

    /// The URL of the names file of `owner`: `owners/<owner>`.
    ///
    /// REQ-PKG-0054
    pub fn owner_names_url(&self, owner: &str) -> String {
        format!("{}/owners/{owner}", self.base_url)
    }

    /// The text of the index file of `package`, as the registry serves it. A
    /// package the registry does not serve is an error for which
    /// [`IndexError::is_missing`] is true.
    ///
    /// REQ-PKG-0051
    pub fn index_text(&self, package: &PackageName) -> Result<String, IndexError> {
        let url = self.index_url(package);
        String::from_utf8(self.fetch(&url)?)
            .map_err(|_| IndexError::new(&url, "the index file is not UTF-8 text"))
    }

    /// The names of the packages `owner` has published: the lines of
    /// `owners/<owner>`, blank lines skipped. An owner the registry has no file
    /// for has none.
    ///
    /// REQ-PKG-0054
    pub fn owner_names(&self, owner: &str) -> Result<Vec<String>, IndexError> {
        let url = self.owner_names_url(owner);
        let bytes = match self.fetch(&url) {
            Ok(bytes) => bytes,
            Err(error) if error.is_missing() => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let text = String::from_utf8(bytes)
            .map_err(|_| IndexError::new(&url, "the names file is not UTF-8 text"))?;
        Ok(text.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect())
    }

    /// The bytes of the archive at `url`, named by the download template of
    /// `config.json`. A reader made by [`RegistryReader::open`] fetches it
    /// through the transport of the scheme of `url`, not of the registry's base
    /// URL: an `https://` archive of a `file://` registry is read over the
    /// network, a `file://` archive of an `https://` registry from the file
    /// system, and any other scheme is refused.
    ///
    /// REQ-PKG-0025, REQ-PKG-0079
    pub fn download(&self, url: &str) -> Result<Vec<u8>, IndexError> {
        let result = match &self.archives {
            ArchiveRoute::SameTransport => self.transport.fetch(url),
            ArchiveRoute::SchemeOfUrl { https } if url.starts_with("https://") => https.fetch(url),
            ArchiveRoute::SchemeOfUrl { .. } if url.starts_with("file://") => {
                FileTransport.fetch(url)
            }
            ArchiveRoute::SchemeOfUrl { .. } => Err(FetchError::Failed(
                "an archive URL starts with `https://` or `file://`".to_owned(),
            )),
        };
        result.map_err(|error| Self::fetch_error(url, error))
    }

    fn fetch(&self, url: &str) -> Result<Vec<u8>, IndexError> {
        self.transport.fetch(url).map_err(|error| Self::fetch_error(url, error))
    }

    fn fetch_error(url: &str, error: FetchError) -> IndexError {
        match error {
            FetchError::NotFound => IndexError::new(url, "not found in the registry").missing(),
            FetchError::Failed(reason) => IndexError::new(url, format!("cannot be read: {reason}")),
        }
    }
}

/// Reads the lines of an index file. A blank line is skipped; every other line
/// is one version of `package`, and no version appears twice.
///
/// REQ-PKG-0014, REQ-PKG-0016, REQ-PKG-0017
fn parse_index(
    url: &str,
    package: &PackageName,
    text: &str,
) -> Result<Vec<IndexEntry>, IndexError> {
    let mut entries: Vec<(usize, IndexEntry)> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        if line.trim().is_empty() {
            continue;
        }
        let entry = IndexEntry::parse(line)
            .map_err(|problem| IndexError::new(url, problem).at_line(number))?;
        if &entry.package != package {
            return Err(IndexError::new(
                url,
                format!("the line is for `{}`, not for `{package}`", entry.package),
            )
            .at_line(number));
        }
        if let Some((first, _)) =
            entries.iter().find(|(_, earlier)| earlier.version == entry.version)
        {
            return Err(IndexError::new(
                url,
                format!("version {} is listed again; it is on line {first}", entry.version),
            )
            .at_line(number));
        }
        entries.push((number, entry));
    }
    Ok(entries.into_iter().map(|(_, entry)| entry).collect())
}
