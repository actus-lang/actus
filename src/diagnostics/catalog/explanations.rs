//! The embedded entries and their lookup.

/// Every entry file, concatenated by `build.rs` in code order and separated by
/// the ASCII record separator U+001E. Each entry begins with `# <code>: `.
static CATALOG: &str = include_str!(concat!(env!("OUT_DIR"), "/diagnostic_catalog.txt"));

/// The character `build.rs` places between two entries.
const RECORD_SEPARATOR: char = '\u{1e}';

/// The code of an entry, read from its heading `# <code>: `.
fn entry_code(markdown: &'static str) -> &'static str {
    let heading = markdown.lines().next().unwrap_or("");
    let heading = heading.strip_prefix("# ").unwrap_or("");
    heading.split_once(": ").map_or(heading, |(code, _)| code)
}

fn entry_from(markdown: &'static str) -> CatalogEntry {
    CatalogEntry { code: entry_code(markdown), markdown }
}

/// One catalog entry: the Markdown file of a code, unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CatalogEntry {
    code: &'static str,
    markdown: &'static str,
}

impl CatalogEntry {
    /// The code the entry explains, for example `E1140`.
    pub const fn code(&self) -> &'static str {
        self.code
    }

    /// The full text of the entry file, byte for byte.
    pub const fn markdown(&self) -> &'static str {
        self.markdown
    }

    /// The title: the text of the first heading without its `E####: ` prefix.
    /// It is empty when the entry has no first heading.
    pub fn title(&self) -> &'static str {
        let heading = self.markdown.lines().next().unwrap_or("");
        let text = heading.strip_prefix("# ").unwrap_or("");
        let prefix = format!("{}: ", self.code);
        text.strip_prefix(prefix.as_str()).unwrap_or(text)
    }
}

/// The entry for `code`, or `None` when the code has no entry: a code that is
/// unknown, retired or listed in `missing.txt`.
pub fn catalog_entry(code: &str) -> Option<CatalogEntry> {
    catalog_entries().find(|entry| entry.code == code)
}

/// Every entry of the catalog, sorted by code.
pub fn catalog_entries() -> impl Iterator<Item = CatalogEntry> {
    CATALOG.split(RECORD_SEPARATOR).filter(|markdown| !markdown.is_empty()).map(entry_from)
}
