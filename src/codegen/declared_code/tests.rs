use crate::ast::{Expr, Program, Stmt, TopLevelDecl};

use super::normalize_program;

fn normalized(source: &str) -> Program {
    let (tokens, errors) = crate::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let mut program = crate::parser::parse(tokens).expect("the source parses");
    crate::modules::DeclarationRegistry::resolve_standalone(&mut program);
    normalize_program(&program)
}

/// The program that the analysis judged: it writes the type of its place at every contextual
/// constructor. REQ-TYPE-0094
fn judged(source: &str) -> Program {
    let analysis = crate::semantic::analyze_resolved(&normalized(source));
    analysis.expect("the program is accepted").program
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
    let program = judged(
        "verb good() -> Result[Int, Int] { return Ok(1); } \
         verb bad() -> Result[Int, Int] { return Err(2); }",
    );
    for (name, variant) in [("good", "Ok"), ("bad", "Err")] {
        let Some(Stmt::Return { value, .. }) = verb_named(&program, name).body.statements.last()
        else {
            panic!("`{name}` returns a value")
        };
        let Expr::Constructor { enum_type: Some(enum_type), variant: found, arguments, .. } = value
        else {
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
    payload bytes at 2 length 1; checksum crc32 over 0 .. 3 at 3; } verb main() { }";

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
        if let Stmt::Expression {
            expression: Expr::Constructor { enum_type: Some(enum_type), .. },
            ..
        }
        | Stmt::Return {
            value: Expr::Constructor { enum_type: Some(enum_type), .. }, ..
        } = statement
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
    let program = judged(
        "verb pick(erg c: Bool) -> Result[Int, Int] { \
         erg x: Result[u8, Int] = if c { return Ok(7); } else { Ok(3) }; drop(x); \
         return if c { Ok(5) } else if c { Err(2) } else { Ok(1) }; }",
    );
    let statements = &verb_named(&program, "pick").body.statements;
    let [Stmt::OwnerDecl { initializer, .. }, _, Stmt::Return { value: returned, .. }] =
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
        judged(&returning_arm_program("case c { true => { return Ok(7); }, false => Ok(3), }"));
    let statements = &verb_named(&program, "pick").body.statements;
    let Some(Stmt::OwnerDecl { initializer: Expr::Case { branches, .. }, .. }) = statements.first()
    else {
        panic!("`pick` binds a `case` value: {statements:?}")
    };
    let types = branches
        .iter()
        .filter_map(|branch| match &branch.body {
            crate::ast::CaseBody::Block(block) => match block.statements.last() {
                Some(Stmt::Return {
                    value: Expr::Constructor { enum_type: Some(enum_type), .. },
                    ..
                }) => Some(enum_type.to_string()),
                _ => None,
            },
            crate::ast::CaseBody::Expression(expression) => match expression.as_ref() {
                Expr::Constructor { enum_type: Some(enum_type), .. } => Some(enum_type.to_string()),
                _ => None,
            },
        })
        .collect::<Vec<_>>();
    assert_eq!(types, ["Result[i64, Int]", "Result[u8, Int]"]);
}

/// The types of the constructors that the assignments of the verb `main` of `program` assign.
fn assigned_constructors(program: &Program) -> Vec<String> {
    verb_named(program, "main")
        .body
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Stmt::Assignment {
                value: Expr::Constructor { enum_type: Some(enum_type), .. },
                ..
            } => Some(enum_type.to_string()),
            _ => None,
        })
        .collect()
}

const PICK: &str = "verb pick(erg c: Bool) -> Result[Int, Int] { if c { return Ok(1); } \
    return Err(2); } ";

/// A binding without a declared type has the return type of the verb, the generic verb or the
/// role method that its initializer calls, so an `Ok` or `Err` assigned to it later is built at
/// that type, and `check` accepts the normalized program.
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0227
#[test]
fn a_value_assigned_to_an_unannotated_binding_is_built_at_the_type_of_its_initializer() {
    let source = format!(
        "{PICK} verb wrap[T](erg item: T) -> Result[T, Int] {{ return Ok(item); }} \
         struct Holder {{ n: Int, }} \
         role Loader {{ verb load(abs self: Self) -> Result[Int, Int]; }} \
         perform Loader for Holder {{ \
         verb load(abs self: Holder) -> Result[Int, Int] {{ return Ok(self.n); }} }} \
         verb main() -> Int {{ erg a = pick(c: true); a = Ok(5); \
         erg b = wrap(item: 1); b = Ok(5); erg d = wrap[Int](item: 1); d = Err(3); \
         erg h = Holder {{ n: 1 }}; erg e = load(self: abs h); e = Ok(5); \
         erg f = if true {{ pick(c: true) }} else {{ pick(c: false) }}; f = Err(4); \
         drop(a); drop(b); drop(d); drop(e); drop(f); return 0; }}"
    );
    let program = judged(&source);
    assert_eq!(assigned_constructors(&program), ["Result[Int, Int]"; 5]);
}

/// A value assigned to a field, and the value of a field in a struct literal, are built at the
/// field's declared type, with the generic arguments of the struct in place of its parameters.
/// REQ-TYPE-0015, REQ-CG-0015, BUG-0227
#[test]
fn a_value_assigned_to_a_field_is_built_at_the_type_of_the_field() {
    let program = judged(
        "struct H { erg r: Result[Int, Int], } struct G[T] { erg r: Result[T, Int], } \
         verb main() -> Int { erg h = H { r: Err(1) }; h.r = Ok(5); \
         erg g = G[u8] { r: Ok(1) }; g.r = Err(2); return 0; }",
    );
    assert_eq!(assigned_constructors(&program), ["Result[Int, Int]", "Result[u8, Int]"]);
    let literal_fields = verb_named(&program, "main")
        .body
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Stmt::OwnerDecl { initializer: Expr::StructLit { fields, .. }, .. } => {
                match &fields[0].value {
                    Expr::Constructor { enum_type: Some(enum_type), .. } => {
                        Some(enum_type.to_string())
                    }
                    other => panic!("the field holds a constructor: {other:?}"),
                }
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(literal_fields, ["Result[Int, Int]", "Result[u8, Int]"]);
}
