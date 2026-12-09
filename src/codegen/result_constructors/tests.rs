use crate::ast::{Expr, Program, Stmt, TopLevelDecl};

use super::normalize_program;

fn normalized(source: &str) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the source parses");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    normalize_program(&program)
}

fn verb_named<'a>(program: &'a Program, name: &str) -> &'a crate::ast::VerbDecl {
    program
        .declarations
        .iter()
        .find_map(|declaration| match declaration {
            TopLevelDecl::Verb(verb) if verb.name == name => Some(verb),
            _ => None,
        })
        .unwrap_or_else(|| panic!("verb `{name}` is in the program"))
}

/// REQ-TYPE-0015
#[test]
fn a_contextual_ok_and_err_become_constructors() {
    let program = normalized(
        "verb good() -> Result[Int, Int] { return Ok(1); } \
         verb bad() -> Result[Int, Int] { return Err(2); }",
    );
    for (name, variant) in [("good", "Ok"), ("bad", "Err")] {
        let Some(Stmt::Return { value: Some(value), .. }) =
            verb_named(&program, name).body.statements.last()
        else {
            panic!("`{name}` returns a value")
        };
        let Expr::Constructor { enum_type, variant: found, arguments, .. } = value else {
            panic!("`{name}` returns a constructor, got {value:?}")
        };
        assert_eq!(enum_type.to_string(), "Result[Int, Int]");
        assert_eq!((found.as_str(), arguments.len()), (variant, 1));
    }
}

const FRAME: &str = "pack FramePack { erg storage: Array[u8, 8]; layout little; fields { \
    erg word_0: u8 at 0; erg word_1: u8 at 8; erg word_2: u8 at 16; erg word_3: u8 at 24; \
    erg word_4: u8 at 32; erg word_5: u8 at 40; erg word_6: u8 at 48; erg word_7: u8 at 56; } } \
    serialize Frame from FramePack { layout little; version u16 at 0; \
    payload bytes at 2 length 1; checksum crc32 over 0 .. 3 at 3; } verb main() { return; }";

/// ADR-0136: the verbs that the compiler generates for a serialization contract
/// build their `Result` and `SerializationError` values as constructors, and
/// hold no dotted call.
/// REQ-CG-0015
#[test]
fn generated_serialization_code_builds_constructors_and_no_dotted_call() {
    let program = normalized(FRAME);
    for name in ["frame_validate", "frame_encode", "frame_decode", "frame_migrate"] {
        let tree = format!("{:?}", verb_named(&program, name).body);
        assert!(!tree.contains("DottedCall {"), "`{name}` holds a dotted call: {tree}");
        let builds_result = name != "frame_validate";
        assert_eq!(tree.contains("Constructor {"), builds_result, "`{name}`: {tree}");
    }
}

/// The types of the constructors that the arms of the `if` value `expression` yield or return.
fn arm_constructors(expression: &Expr) -> Vec<String> {
    let Expr::If { then_branch, else_branch, .. } = expression else { return Vec::new() };
    let mut blocks = vec![then_branch];
    let mut found = Vec::new();
    match else_branch {
        Some(crate::ast::IfBranch::Block(block)) => blocks.push(block),
        Some(crate::ast::IfBranch::ElseIf(nested)) => found.extend(arm_constructors(nested)),
        None => {}
    }
    for statement in blocks.into_iter().flat_map(|block| &block.statements) {
        if let Stmt::Expression { expression: Expr::Constructor { enum_type, .. }, .. }
        | Stmt::Return { value: Some(Expr::Constructor { enum_type, .. }), .. } = statement
        {
            found.push(enum_type.to_string());
        }
    }
    found
}

/// The `Ok` and `Err` that the arms of an `if` value yield become constructors of the type the
/// `if` is expected to be, and a `return` in an arm keeps the verb's own type.
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0224
#[test]
fn the_arms_of_an_if_value_build_constructors_of_its_expected_type() {
    let program = normalized(
        "verb pick(erg c: Bool) -> Result[Int, Int] { \
         erg x: Result[u8, Int] = if c { return Ok(7); } else { Ok(3) }; \
         return if c { Ok(5) } else if c { Err(2) } else { Ok(1) }; }",
    );
    let statements = &verb_named(&program, "pick").body.statements;
    let [Stmt::OwnerDecl { initializer, .. }, Stmt::Return { value: Some(returned), .. }] =
        statements.as_slice()
    else {
        panic!("`pick` binds and returns an `if` value: {statements:?}")
    };
    assert_eq!(arm_constructors(initializer), ["Result[Int, Int]", "Result[u8, Int]"]);
    assert_eq!(arm_constructors(returned), ["Result[Int, Int]"; 3]);
}

/// The verb `pick` of the bug #225 programs: an owner of `Result[u8, Int]` receives `VALUE`, a
/// conditional value with an arm that returns from a verb returning `Result[i64, Int]`.
fn returning_arm_program(value: &str) -> String {
    format!(
        "verb pick(erg c: Bool) -> Result[i64, Int] {{ erg x: Result[u8, Int] = {value}; \
         return case x {{ Result.Ok(n) => Ok(n as i64), Result.Err(e) => Err(e), }}; }}"
    )
}

/// `check` analyzes the normalized program: a `return` in the arm of a `case` value or an `if`
/// value returns from the verb, so its `Ok` is built at the verb's return type and the program
/// is accepted.
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225
#[test]
fn a_return_in_a_conditional_value_arm_passes_the_check_of_the_normalized_program() {
    for value in [
        "case c { true => { return Ok(7); }, false => Ok(3), }",
        "case c { true => { erg y = 4; return Err(y); }, false => Ok(3), }",
        "if c { return Ok(7); } else { Ok(3) }",
        "if c { Ok(3) } else { return Ok(7); }",
    ] {
        let program = normalized(&returning_arm_program(value));
        let analysis = crate::semantic::analyze_resolved(&program);
        assert!(analysis.is_ok(), "{value}: {:?}", analysis.err());
    }
}

/// The `Ok` of a `return` in a block arm of a `case` value is built at the verb's return type,
/// and the `Ok` that the other arm yields at the type of the `case`.
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0225
#[test]
fn a_return_in_a_case_arm_builds_a_constructor_of_the_verbs_type() {
    let program =
        normalized(&returning_arm_program("case c { true => { return Ok(7); }, false => Ok(3), }"));
    let statements = &verb_named(&program, "pick").body.statements;
    let Some(Stmt::OwnerDecl { initializer: Expr::Case { branches, .. }, .. }) = statements.first()
    else {
        panic!("`pick` binds a `case` value: {statements:?}")
    };
    let types = branches
        .iter()
        .filter_map(|branch| match &branch.body {
            crate::ast::CaseBody::Block(block) => match block.statements.last() {
                Some(Stmt::Return { value: Some(Expr::Constructor { enum_type, .. }), .. }) => {
                    Some(enum_type.to_string())
                }
                _ => None,
            },
            crate::ast::CaseBody::Expression(expression) => match expression.as_ref() {
                Expr::Constructor { enum_type, .. } => Some(enum_type.to_string()),
                _ => None,
            },
        })
        .collect::<Vec<_>>();
    assert_eq!(types, ["Result[i64, Int]", "Result[u8, Int]"]);
}
