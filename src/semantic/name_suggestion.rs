//! The closest declared name to a misspelled one, for rename fixes and for
//! the suggestion of an import selection (REQ-MOD-0018).

/// The one declared name that `wrong` was most likely meant to be, or `None`
/// when no name is close or when two names are equally close.
///
/// Names are compared without regard to case, so a name that differs only in
/// case is at distance 0. A candidate is close when its edit distance (one
/// insertion, deletion or substitution each) is at most 2 and at most a third
/// of the length of the longer name. The best distance must belong to exactly
/// one distinct candidate, because a rename that guesses between two names
/// could change the program's meaning. A candidate equal to `wrong` is never
/// offered.
pub(crate) fn closest_name<'a>(
    wrong: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let wrong_lower = wrong.to_lowercase();
    let mut best: Option<(usize, &str)> = None;
    let mut tied = false;
    for candidate in candidates {
        if candidate == wrong {
            continue;
        }
        let distance = edit_distance(&wrong_lower, &candidate.to_lowercase());
        let longest = wrong.chars().count().max(candidate.chars().count());
        if distance > 2 || distance > longest / 3 {
            continue;
        }
        match best {
            Some((best_distance, name)) if distance == best_distance => {
                tied |= name != candidate;
            }
            Some((best_distance, _)) if distance > best_distance => {}
            _ => {
                best = Some((distance, candidate));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, name)| name.to_owned())
}

/// The Levenshtein distance between two names.
fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    for (row, left_char) in left.chars().enumerate() {
        let mut current = vec![row + 1];
        for (column, right_char) in right.iter().enumerate() {
            let substitution = previous[column] + usize::from(left_char != *right_char);
            current.push(substitution.min(previous[column + 1] + 1).min(current[column] + 1));
        }
        previous = current;
    }
    previous[right.len()]
}
