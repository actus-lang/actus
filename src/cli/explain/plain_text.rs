//! Terminal text of a catalog entry: the Markdown markers of headings and
//! fences are removed and code is shown as plain text indented by four spaces.

const CODE_INDENT: &str = "    ";

/// Converts the Markdown of a catalog entry to plain terminal text.
///
/// A heading keeps its words without the leading `#` marks. A fenced block
/// loses its fence lines, including the info string, and each of its lines is
/// indented by four spaces. Paragraphs, list items, inline code and blank
/// lines stay as written. The result has no trailing blank lines and no final
/// newline.
pub(super) fn plain_text(markdown: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut open_fence: Option<usize> = None;
    for line in markdown.lines() {
        match open_fence {
            Some(width) if closes_fence(line, width) => open_fence = None,
            Some(_) => lines.push(indented_code_line(line)),
            None => match fence_width(line) {
                Some(width) => open_fence = Some(width),
                None => lines.push(heading_text(line).unwrap_or(line).to_owned()),
            },
        }
    }
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn indented_code_line(line: &str) -> String {
    if line.trim().is_empty() { String::new() } else { format!("{CODE_INDENT}{line}") }
}

/// The number of backticks that open a fence on this line, when it opens one.
fn fence_width(line: &str) -> Option<usize> {
    let width = line.bytes().take_while(|&byte| byte == b'`').count();
    (width >= 3).then_some(width)
}

/// A closing fence has at least as many backticks as the opening one and
/// nothing after them.
fn closes_fence(line: &str, width: usize) -> bool {
    let ticks = line.bytes().take_while(|&byte| byte == b'`').count();
    ticks >= width && line[ticks..].trim().is_empty()
}

/// The text of an ATX heading (`#` to `######` and a space), without its marks.
fn heading_text(line: &str) -> Option<&str> {
    let marks = line.bytes().take_while(|&byte| byte == b'#').count();
    if !(1..=6).contains(&marks) {
        return None;
    }
    line[marks..].strip_prefix(' ').map(str::trim)
}
