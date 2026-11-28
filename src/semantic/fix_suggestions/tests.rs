use crate::ast::Program;
use crate::lexer::scan;
use crate::parser::parse;
use crate::semantic::{SemanticError, analyze};

use super::{SuggestedFix, suggest_semantic_fixes};

fn program(source: &str) -> Program {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    parse(tokens).expect("the source parses")
}

fn failure(program: &Program) -> SemanticError {
    analyze(program).expect_err("the program has a semantic error")
}

fn fixes(source: &str) -> Vec<SuggestedFix> {
    let program = program(source);
    suggest_semantic_fixes(&failure(&program), &[&program], source, 0)
}

/// Applies the edits of the only fix, from the last to the first.
fn applied(source: &str) -> String {
    let fixes = fixes(source);
    assert_eq!(fixes.len(), 1, "{fixes:?}");
    let mut result = source.to_owned();
    for edit in fixes[0].edits.iter().rev() {
        result.replace_range(edit.span.start..edit.span.end, &edit.replacement);
    }
    result
}

const HEAD: &str = "enum Color {\n    Red,\n    Green,\n}\n\nverb name(abs c: Color) -> Int {\n    return case c {\n";
const TAIL: &str = "    };\n}\n\nverb main() {}\n";

fn colors(arms: &str) -> String {
    format!("{HEAD}{arms}{TAIL}")
}

#[test]
fn removing_an_arm_keeps_a_comment_on_the_line_before() {
    let source = colors("        _ => 0,\n        # the red case\n        Color.Red => 1,\n");
    let fixed = applied(&source);
    assert_eq!(fixed, colors("        _ => 0,\n        # the red case\n"));
}

#[test]
fn removing_an_arm_takes_its_whole_line_and_a_trailing_comment() {
    let source =
        colors("        _ => 0,\n        Color.Red => 1, # dead\n        Color.Green => 2,\n");
    assert_eq!(applied(&source), colors("        _ => 0,\n        Color.Green => 2,\n"));
}

#[test]
fn removing_the_last_arm_without_a_comma_leaves_the_one_before() {
    let source = colors("        _ => 0,\n        Color.Red => 1\n");
    assert_eq!(applied(&source), colors("        _ => 0,\n"));
}

#[test]
fn an_arm_that_shares_its_line_is_removed_from_the_previous_token() {
    let source = colors("        _ => 0, Color.Red => 1,\n");
    assert_eq!(applied(&source), colors("        _ => 0,\n"));
}

#[test]
fn the_same_input_gives_the_same_fixes_every_time() {
    let source = colors("        _ => 0,\n        Color.Red => 1,\n");
    assert_eq!(fixes(&source), fixes(&source));
}

#[test]
fn fixes_of_two_programs_do_not_depend_on_each_other() {
    let size = |field: &str, other: &str| {
        format!(
            "struct Size {{\n    width: Int,\n    height: Int,\n}}\n\nverb main() {{\n    erg s: Size = Size {{ {field}: 1, {other}: 2, }};\n}}\n"
        )
    };
    let (first, second) = (size("widt", "height"), size("heigh", "width"));
    let first_program = program(&first);
    let second_program = program(&second);
    let first_error = failure(&first_program);
    let second_error = failure(&second_program);

    let before = suggest_semantic_fixes(&first_error, &[&first_program], &first, 0);
    let other = suggest_semantic_fixes(&second_error, &[&second_program], &second, 0);
    let after = suggest_semantic_fixes(&first_error, &[&first_program], &first, 0);

    assert_eq!(before, after);
    assert_ne!(before, other);
    assert_eq!(before[0].title, "rename to `width`");
}

#[test]
fn an_offset_base_moves_the_edits_but_not_the_choice() {
    let source = colors("        _ => 0,\n        Color.Red => 1,\n");
    let program = program(&source);
    let mut error = failure(&program);
    let plain = suggest_semantic_fixes(&error, &[&program], &source, 0);
    error.span = crate::lexer::SourceSpan::new(error.span.start + 100, error.span.end + 100);
    let shifted = suggest_semantic_fixes(&error, &[&program], &source, 100);
    assert_eq!(shifted[0].edits[0].span.start, plain[0].edits[0].span.start + 100);
    assert_eq!(shifted[0].edits[0].span.end, plain[0].edits[0].span.end + 100);
}
