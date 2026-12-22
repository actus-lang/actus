//! Unit tests of the semantic module: choosing the closest name, and the
//! generated locals of scalar arguments.

use super::generated_locals::normalize_program;
use super::name_suggestion::closest_name;
use crate::ast::{Expr, Role, Stmt, TopLevelDecl};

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
/// (`config::SLOTS`), the way the programs of a compilation plan hold it.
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

/// REQ-MOD-0014
///
/// A capacity that names a constant holds the value of that constant once the
/// program is annotated, whatever qualifier the declaration was written with.
#[test]
fn a_capacity_that_names_a_constant_holds_its_value_after_annotation() {
    let program = program_with_qualified_constant(
        "open const SLOTS: Usize = 4; struct Holder { erg items: Array[Int, SLOTS], } \
         verb main() -> Int { return 0; }",
    );
    super::analyzer::analyze_resolved(&program)
        .expect("the capacity was folded to the value of the constant at annotation");
}

/// REQ-MOD-0014
///
/// Constants of one member name are two constants: the capacity holds the value
/// of the one it names, and no other constant decides it.
#[test]
fn a_member_name_that_two_constants_share_does_not_decide_a_capacity() {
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
    super::analyzer::analyze_resolved(&program)
        .expect("the capacity holds the value of the constant it names");
}

/// REQ-MOD-0001, REQ-MOD-0010
///
/// A constant registered under its qualified name is not writable by its bare
/// member name.
#[test]
fn a_bare_member_name_is_not_a_writable_constant() {
    let program = program_with_qualified_constant(
        "open const SLOTS: Usize = 4; verb main() -> Int { return SLOTS as Int; }",
    );
    let error = super::analyzer::analyze_resolved(&program)
        .expect_err("a bare use of a qualified constant is not a constant");
    assert!(matches!(error.kind, super::errors::SemanticErrorKind::UndeclaredIdentifier { .. }));
}

fn parse_source(source: &str) -> crate::ast::Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    crate::parser::parse(tokens).expect("source should parse")
}

/// REQ-OWN-0067
#[test]
fn materializes_pure_scalar_abs_arguments_in_source_order() {
    let program = parse_source(
        "verb read(abs value: u32) { return; } verb main() { erg index: u32 = 1u32; read(value: abs (index + 1u32)); }",
    );
    let normalized = normalize_program(&program);
    let TopLevelDecl::Verb(main) = &normalized.declarations[1] else {
        panic!("expected main verb")
    };
    assert_eq!(main.body.statements.len(), 3);
    let Stmt::OwnerDecl { name, role, ty, .. } = &main.body.statements[1] else {
        panic!("expected generated owner")
    };
    assert_eq!(name, "__actus_generated_0");
    assert_eq!(*role, Role::Erg);
    assert_eq!(ty.as_deref(), Some("u32"));
    let Stmt::Expression { expression: Expr::Call { arguments, .. }, .. } =
        &main.body.statements[2]
    else {
        panic!("expected normalized call")
    };
    assert!(matches!(
        arguments[0].expression,
        Expr::Identifier { ref name, .. } if name == "__actus_generated_0"
    ));
    crate::semantic::analyze(&program).expect("generated scalar call should remain valid");
}

#[test]
fn leaves_calls_outside_the_pure_scalar_boundary_unchanged() {
    let program = parse_source(
        "verb read(abs value: u32) { return; } verb make() -> u32 { return 1u32; } verb main() { read(value: abs make()); }",
    );
    let normalized = normalize_program(&program);
    let TopLevelDecl::Verb(main) = &normalized.declarations[2] else {
        panic!("expected main verb")
    };
    assert_eq!(main.body.statements.len(), 1);
    let Stmt::Expression { expression: Expr::Call { arguments, .. }, .. } =
        &main.body.statements[0]
    else {
        panic!("expected original call")
    };
    assert!(matches!(arguments[0].expression, Expr::Call { ref callee, .. } if callee == "make"));
    // A scalar call result is a value that `abs` reads (ADR-0151).
    assert!(crate::semantic::analyze(&program).is_ok());
}

#[test]
fn leaves_borrowed_and_aggregate_arguments_outside_the_generated_boundary() {
    let borrowed = parse_source(
        "verb read(abs value: u32) { return; } verb main() { erg source: u32 = 1u32; read(value: abs ref source); }",
    );
    assert_eq!(normalize_program(&borrowed), borrowed);
    assert!(crate::semantic::analyze(&borrowed).is_ok());

    let aggregate = parse_source(
        "verb read(abs value: Array[u32, 2]) { return; } verb main() { erg values: Array[u32, 2] = Array[u32, 2](); read(value: abs values); }",
    );
    assert_eq!(normalize_program(&aggregate), aggregate);
    assert!(crate::semantic::analyze(&aggregate).is_ok());
}

#[test]
fn avoids_source_name_collisions_for_generated_locals() {
    let program = parse_source(
        "verb read(abs value: u32) { return; } verb main() { erg __actus_generated_0: u32 = 1u32; read(value: abs (1u32 + 1u32)); }",
    );
    let normalized = normalize_program(&program);
    let TopLevelDecl::Verb(main) = &normalized.declarations[1] else {
        panic!("expected main verb")
    };
    let Stmt::OwnerDecl { name, .. } = &main.body.statements[1] else {
        panic!("expected generated owner")
    };
    assert_eq!(name, "__actus_generated_1");
}

/// REQ-OWN-0068
#[test]
fn generated_read_does_not_hide_a_prior_move() {
    let program = parse_source(
        "verb consume(dat value: Buffer) { return; } verb read(abs value: Int) { return; } verb main() { erg source: Buffer = Buffer[4]; consume(value: dat source); read(value: abs (buffer_length(buffer: abs source) + 1)); }",
    );
    assert!(crate::semantic::analyze(&program).is_err());
}

/// REQ-CG-0048
#[test]
fn the_rewriting_before_analysis_gives_every_node_an_identity_of_its_own() {
    let program = parse_source(
        "enum Fault { Bad, } struct Pair { erg left: Int, erg right: Int, } \
         verb read(abs value: Int) -> Int { return value; } \
         verb load() -> Result[Int, Fault] { return Ok(1); } \
         verb ready() -> Result[Bool, Fault] { return Ok(true); } \
         verb main(abs flag: Bool, abs key: Int) -> Result[Int, Fault] { \
             erg pair = Pair { left: read(value: abs (key + 1)), right: load()? + load()?, }; \
             erg both: Bool = flag && ready()?; \
             erg either: Bool = (flag || ready()?) && both; \
             erg chosen: Int = (case key { 1 => pair, _ => Pair { left: 0, right: 0, }, }).left; \
             erg sum: Int = read(value: abs (chosen + 2)) + if both { load()? } else { 0 }; \
             sum += if either { load()? } else if ready()? { 1 } else { 2 }; \
             return Ok(sum); \
         }",
    );
    let nodes = |program: &crate::ast::Program| match program.declarations.last() {
        Some(TopLevelDecl::Verb(main)) => main.node_ids.count(),
        _ => panic!("expected main verb"),
    };
    let normalized = normalize_program(&program);
    assert!(nodes(&normalized) > nodes(&program), "the rewriting adds nodes to `main`");
    assert_eq!(normalized.node_identity_faults(), Vec::new());
}

/// REQ-CG-0049
///
/// A capacity that the analysis rewrites to the value of the constant it names
/// is that value: the array is the type that writes the value as a literal.
#[test]
fn a_capacity_rewritten_to_the_value_of_a_constant_has_the_identity_of_the_value() {
    use crate::ast::{DeclarationIdentity, HeldType, NodeIds, TypeName};
    let span = crate::lexer::SourceSpan::new(0, 0);
    let builtin = |name: &str, arguments| TypeName::builtin(name, arguments, None, span);
    let mut analyzer = super::analyzer::Analyzer::default();
    analyzer.constants.insert("SLOTS".to_owned(), builtin("Usize", Vec::new()));
    analyzer.constant_initializers.insert(
        "SLOTS".to_owned(),
        Expr::Integer { value: "4".to_owned(), suffix: None, span, id: NodeIds::default().fresh() },
    );
    let named = DeclarationIdentity::Unknown { spelling: "SLOTS".to_owned() };
    let capacity = TypeName::resolved(named, "SLOTS", Vec::new(), None, span);
    let mut array = builtin("Array", vec![builtin("Int", Vec::new()), capacity]);
    let literal = TypeName::constant("4", "4", span);
    let written = builtin("Array", vec![builtin("Int", Vec::new()), literal]);

    analyzer.normalize_array_capacities(&mut array).expect("the capacity names a constant");

    assert_eq!(array.arguments[1].name, "4");
    assert_eq!(array, written);
    assert_eq!(HeldType::of(&array), HeldType::of(&written));
}

/// The owners that the analysis declares in the body of the last verb of `program`.
fn owners_made_by_the_analysis(program: &crate::ast::Program) -> usize {
    let Some(TopLevelDecl::Verb(verb)) = program.declarations.last() else {
        panic!("the last declaration is a verb");
    };
    let made = |statement: &&Stmt| {
        matches!(statement, Stmt::OwnerDecl { origin: crate::ast::BindingOrigin::Analysis, .. })
    };
    verb.body.statements.iter().filter(made).count()
}

/// REQ-CG-0053
///
/// The program that comes back with the records is the one the analysis
/// judged: it holds the nodes that the rewrites of the analysis added, which
/// the program given to the analysis does not have.
#[test]
fn the_analysis_returns_the_program_it_judged_after_its_rewrites() {
    let written = parse_source(
        "verb parse() -> Result[Int, Int] { return Ok(1); } \
         verb main() -> Result[Int, Int] { erg sum: Int = parse()? + parse()?; return Ok(sum); }",
    );
    let analysis = super::analyze_program(&written).expect("the program is accepted");

    let mut resolved = written.clone();
    crate::modules::DeclarationRegistry::resolve_standalone(&mut resolved);
    assert_eq!(analysis.program, normalize_program(&resolved));
    assert_eq!(owners_made_by_the_analysis(&resolved), 0);
    assert_eq!(owners_made_by_the_analysis(&analysis.program), 2);
    assert_eq!(super::analyze(&written), Ok(analysis.model));
}
