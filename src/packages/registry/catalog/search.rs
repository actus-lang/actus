use super::catalog_file::{Catalog, CatalogEntry};

impl Catalog {
    /// The packages that match every word of `words`, best match first. A
    /// package matches when each word occurs, without regard to case, in its
    /// name or its description. The more of the words occur in the name, the
    /// earlier a package is listed; equal matches keep the order of the
    /// catalog, which is by name. No word matches nothing.
    ///
    /// REQ-CLI-0025
    pub fn search<'catalog>(&'catalog self, words: &[String]) -> Vec<&'catalog CatalogEntry> {
        let words: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut matches: Vec<(usize, &CatalogEntry)> = self
            .packages
            .iter()
            .filter_map(|entry| {
                let name = entry.name.to_lowercase();
                let description = entry.description.as_deref().unwrap_or_default().to_lowercase();
                let all_occur =
                    words.iter().all(|word| name.contains(word) || description.contains(word));
                let in_name = words.iter().filter(|word| name.contains(word.as_str())).count();
                all_occur.then_some((in_name, entry))
            })
            .collect();
        matches.sort_by_key(|(in_name, _)| std::cmp::Reverse(*in_name));
        matches.into_iter().map(|(_, entry)| entry).collect()
    }
}
