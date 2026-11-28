use super::plain_text::plain_text;

#[test]
fn a_heading_loses_its_marks() {
    assert_eq!(
        plain_text("# Title: moved\n\n## Example\n\ntext"),
        "Title: moved\n\nExample\n\ntext"
    );
}

#[test]
fn a_fenced_block_is_indented_and_loses_fence_and_info_string() {
    let markdown = "text\n\n```actus fails=E1005\nverb main() {\n}\n```\n\nafter";
    assert_eq!(plain_text(markdown), "text\n\n    verb main() {\n    }\n\nafter");
}

#[test]
fn a_hash_inside_a_fence_is_code_not_a_heading() {
    assert_eq!(plain_text("```\n# comment\n```"), "    # comment");
}

#[test]
fn blank_lines_inside_a_fence_stay_empty() {
    assert_eq!(plain_text("```\na\n\nb\n```"), "    a\n\n    b");
}

#[test]
fn a_longer_fence_is_closed_only_by_an_equally_long_fence() {
    assert_eq!(plain_text("````\n```\ninner\n```\n````"), "    ```\n    inner\n    ```");
}

#[test]
fn list_items_and_inline_code_are_kept() {
    let markdown = "- one `code`\n- two\n\n1. first";
    assert_eq!(plain_text(markdown), markdown);
}

#[test]
fn trailing_blank_lines_are_removed() {
    assert_eq!(plain_text("text\n\n\n"), "text");
}

#[test]
fn a_hash_without_a_space_is_not_a_heading() {
    assert_eq!(plain_text("#tag and ####### seven"), "#tag and ####### seven");
}
