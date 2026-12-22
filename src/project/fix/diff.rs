/// The lines of context around a change in a hunk.
const CONTEXT: usize = 3;

/// The largest table of the line comparison; a larger change is written as
/// the removal of the old lines and the addition of the new ones.
const COMPARISON_LIMIT: usize = 16_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Same,
    Removed,
    Added,
}

/// The unified diff from `original` to `fixed` as `git diff` writes it, with
/// `path` in the `a/` and `b/` headers; empty when the texts are equal
/// (REQ-CLI-0004). The result depends only on the two texts.
pub(super) fn unified_diff(path: &str, original: &str, fixed: &str) -> String {
    if original == fixed {
        return String::new();
    }
    let old: Vec<&str> = original.split_inclusive('\n').collect();
    let new: Vec<&str> = fixed.split_inclusive('\n').collect();
    let operations = line_operations(&old, &new);
    let mut text = format!("--- a/{path}\n+++ b/{path}\n");
    for (first, last) in hunk_ranges(&operations) {
        write_hunk(&mut text, &operations[first..last], &line_counts(&operations[..first]));
    }
    text
}

/// The comparison of two line lists: the lines in common at the ends are
/// matched, the lines between them by their longest common subsequence.
fn line_operations<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(Kind, &'a str)> {
    let prefix = old.iter().zip(new).take_while(|(left, right)| left == right).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(left, right)| left == right)
        .count();
    let (old_middle, new_middle) =
        (&old[prefix..old.len() - suffix], &new[prefix..new.len() - suffix]);
    let mut operations: Vec<(Kind, &str)> =
        old[..prefix].iter().map(|line| (Kind::Same, *line)).collect();
    operations.extend(middle_operations(old_middle, new_middle));
    operations.extend(old[old.len() - suffix..].iter().map(|line| (Kind::Same, *line)));
    operations
}

fn middle_operations<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(Kind, &'a str)> {
    let removed = old.iter().map(|line| (Kind::Removed, *line));
    let added = new.iter().map(|line| (Kind::Added, *line));
    if old.is_empty() || new.is_empty() || old.len().saturating_mul(new.len()) > COMPARISON_LIMIT {
        return removed.chain(added).collect();
    }
    let width = new.len() + 1;
    let mut common = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i * width + j] = if old[i] == new[j] {
                common[(i + 1) * width + j + 1] + 1
            } else {
                common[(i + 1) * width + j].max(common[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut operations = Vec::new();
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            operations.push((Kind::Same, old[i]));
            i += 1;
            j += 1;
        } else if j == new.len()
            || (i < old.len() && common[(i + 1) * width + j] >= common[i * width + j + 1])
        {
            operations.push((Kind::Removed, old[i]));
            i += 1;
        } else {
            operations.push((Kind::Added, new[j]));
            j += 1;
        }
    }
    operations
}

/// The operation ranges of the hunks: each change with its context, joined
/// with the next one when their contexts meet.
fn hunk_ranges(operations: &[(Kind, &str)]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (index, (kind, _)) in operations.iter().enumerate() {
        if *kind == Kind::Same {
            continue;
        }
        let start = index.saturating_sub(CONTEXT);
        let end = (index + CONTEXT + 1).min(operations.len());
        match ranges.last_mut() {
            Some(last) if start <= last.1 => last.1 = end,
            _ => ranges.push((start, end)),
        }
    }
    ranges
}

/// The numbers of old and new lines among `operations`.
fn line_counts(operations: &[(Kind, &str)]) -> (usize, usize) {
    operations.iter().fold((0, 0), |(old, new), (kind, _)| match kind {
        Kind::Same => (old + 1, new + 1),
        Kind::Removed => (old + 1, new),
        Kind::Added => (old, new + 1),
    })
}

fn write_hunk(text: &mut String, hunk: &[(Kind, &str)], before: &(usize, usize)) {
    let (old_count, new_count) = line_counts(hunk);
    let old_start = before.0 + usize::from(old_count > 0);
    let new_start = before.1 + usize::from(new_count > 0);
    text.push_str(&format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"));
    for (kind, line) in hunk {
        text.push(match kind {
            Kind::Same => ' ',
            Kind::Removed => '-',
            Kind::Added => '+',
        });
        text.push_str(line);
        if !line.ends_with('\n') {
            text.push_str("\n\\ No newline at end of file\n");
        }
    }
}
