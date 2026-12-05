//! Unit tests of the semantic module: choosing the closest name.

use super::name_suggestion::closest_name;

#[test]
fn offers_the_unique_closest_name() {
    assert_eq!(closest_name("heigth", ["width", "height"]), Some("height".to_owned()));
    assert_eq!(closest_name("valu", ["value", "factor"]), Some("value".to_owned()));
}

#[test]
fn a_case_difference_counts_as_a_match() {
    assert_eq!(closest_name("Height", ["height", "width"]), Some("height".to_owned()));
}

#[test]
fn two_equally_close_names_offer_nothing() {
    assert_eq!(closest_name("lengtx", ["length", "lengty"]), None);
}

#[test]
fn a_repeated_candidate_is_not_a_tie() {
    assert_eq!(closest_name("lengtx", ["length", "length"]), Some("length".to_owned()));
}

#[test]
fn a_closer_name_wins_over_a_farther_one() {
    assert_eq!(closest_name("colour", ["color", "colo"]), Some("color".to_owned()));
}

#[test]
fn distance_is_limited_to_two_and_a_third_of_the_length() {
    assert_eq!(closest_name("x", ["y"]), None);
    assert_eq!(closest_name("abc", ["abd"]), Some("abd".to_owned()));
    assert_eq!(closest_name("ab", ["ac"]), None);
    assert_eq!(closest_name("abcdefghi", ["abcdefgxy"]), Some("abcdefgxy".to_owned()));
    assert_eq!(closest_name("abcdefghijkl", ["abcdefghxyz"]), None);
    assert_eq!(closest_name("scale", ["factor", "value"]), None);
}

#[test]
fn the_misspelled_name_itself_is_not_offered() {
    assert_eq!(closest_name("value", ["value"]), None);
}

/// A program whose constant is registered under the name its importer writes
/// (`config::SLOTS`), the way the programs of a compilation plan hold it, and
/// whose type names it by the bare member name, because the declaration of the
/// type came from another unit and its qualifier is not there.
fn program_with_qualified_constant(source: &str) -> crate::ast::Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "{errors:?}");
    let mut program = crate::parser::parse(tokens).expect("fixture parses");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    for declaration in &mut program.declarations {
        if let crate::ast::TopLevelDecl::Constant(constant) = declaration {
            constant.name = format!("config::{}", constant.name);
        }
    }
    program
}

/// REQ-MOD-0010
///
/// A phase limit, removed by the type step of ADR-0141. A type that reached this
/// program without its qualifier names a constant by its bare member name when
/// no other constant has that name.
#[test]
fn a_type_names_the_only_constant_of_its_member_name_without_the_qualifier() {
    let program = program_with_qualified_constant(
        "open const SLOTS: Usize = 4; struct Holder { erg items: Array[Int, SLOTS], } \
         verb main() -> Int { return 0; }",
    );
    super::analyzer::analyze_resolved(&program)
        .expect("the capacity is found by the member name of the only constant that has it");
}

/// REQ-MOD-0010
#[test]
fn a_member_name_that_two_constants_share_names_no_capacity() {
    let mut program = program_with_qualified_constant(
        "open const SLOTS: Usize = 4; struct Holder { erg items: Array[Int, SLOTS], } \
         verb main() -> Int { return 0; }",
    );
    let other = program
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            crate::ast::TopLevelDecl::Constant(constant) => Some(constant.clone()),
            _ => None,
        })
        .map(|mut constant| {
            constant.name = "other::SLOTS".to_owned();
            crate::ast::TopLevelDecl::Constant(constant)
        })
        .expect("the fixture has a constant");
    program.declarations.push(other);
    let error = super::analyzer::analyze_resolved(&program)
        .expect_err("two constants of one member name must not be guessed");
    assert!(matches!(error.kind, super::errors::SemanticErrorKind::InvalidArrayCapacity { .. }));
}

/// REQ-MOD-0001, REQ-MOD-0010
///
/// The bare member name is no constant a program may write.
#[test]
fn the_member_name_fallback_does_not_make_the_bare_constant_writable() {
    let program = program_with_qualified_constant(
        "open const SLOTS: Usize = 4; verb main() -> Int { return SLOTS as Int; }",
    );
    let error = super::analyzer::analyze_resolved(&program)
        .expect_err("a bare use of a qualified constant is not a constant");
    assert!(matches!(error.kind, super::errors::SemanticErrorKind::UndeclaredIdentifier { .. }));
}
