//! A type that the analysis makes for a value has the identity of what the value's type names
//! (REQ-CG-0049): the type parameter or the declared type that an operand has, and a builtin
//! type only for a name that the language declares. A name alone is never made a type.

use actus::ast::{DeclarationIdentity, HeldType, TypeName};
use actus::lexer::SourceSpan;
use actus::semantic::{
    Analysis, CallableId, Callee, Resolution, ResolvedCall, analyze, analyze_program,
};

const IDENTITY: &str = "verb id[X](dat x: X) -> X { return x; } ";
const POINT: &str = "struct P { n: Int, } verb make(erg n: Int) -> P { return P { n: n, }; } ";

fn analyzed(source: &str) -> Result<Analysis, String> {
    let program = actus::parser::parse(actus::lexer::scan(source).0).expect(source);
    analyze_program(&program).map_err(|error| {
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        format!("{} {}", diagnostic.code(), diagnostic.message())
    })
}

/// The code and the message of the fault of `source`, and the text that the fault points at.
fn fault_and_place(source: &str) -> Option<(String, String)> {
    let program = actus::parser::parse(actus::lexer::scan(source).0).expect(source);
    analyze(&program).err().map(|error| {
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        let fault = format!("{} {}", diagnostic.code(), diagnostic.message());
        (fault, source[error.span.start..error.span.end].to_owned())
    })
}

/// Whether `type_name` and every part of it names a declaration.
fn names_declarations(type_name: &TypeName) -> bool {
    type_name.resolved_identity().is_some_and(|identity| identity.names_a_declaration())
        && type_name.arguments.iter().all(names_declarations)
}

/// The verb that each call of the program names, with the types that the call gives it.
fn called_verbs(analysis: &Analysis) -> Vec<(String, Vec<TypeName>)> {
    let place = SourceSpan::new(0, 0);
    let written = |given: &[HeldType]| given.iter().map(|held| held.type_name(place)).collect();
    let called = analysis.resolutions().iter().filter_map(|resolution| match resolution {
        Resolution::Call(ResolvedCall {
            callee: Callee::Callable(CallableId::Verb { verb, type_arguments }),
            ..
        }) => match verb.identity() {
            DeclarationIdentity::Declaration(path) => {
                Some((path.name().to_owned(), written(type_arguments)))
            }
            _ => None,
        },
        _ => None,
    });
    called.collect()
}

/// Whether every type that a generic call of the program gives a type parameter names
/// declarations.
fn every_given_type_names_declarations(analysis: &Analysis) -> bool {
    called_verbs(analysis).iter().flat_map(|(_, given)| given).all(names_declarations)
}

/// The types that the calls of `id`, which are all in the body of one generic verb, give its
/// parameter.
fn given_to_id(analysis: &Analysis) -> Vec<TypeName> {
    let called = called_verbs(analysis).into_iter().filter(|(name, _)| name == "id");
    called.map(|(_, mut given)| given.remove(0)).collect()
}

/// REQ-CG-0049, REQ-TYPE-0047
#[test]
fn an_operator_over_a_number_of_a_type_parameter_computes_a_value_of_the_parameter() {
    let source = format!(
        "{IDENTITY}verb neg[T: Numeric](erg a: T) -> T {{ return id(x: -a); }} \
         verb main() -> Int {{ return neg(a: 1); }}"
    );
    let model = analyzed(&source).expect("the program is accepted");
    let given = given_to_id(&model);

    assert_eq!(given.len(), 1, "{:?}", given);
    assert!(given[0].resolved_identity().is_some_and(|identity| identity.is_type_parameter()));
    assert!(every_given_type_names_declarations(&model));
}

/// REQ-CG-0049, REQ-COPY-0032
#[test]
fn the_copy_of_a_number_of_a_type_parameter_is_a_value_of_the_parameter() {
    let source = format!(
        "{IDENTITY}verb twice[T: Numeric](abs v: T) -> T {{ \
         erg again = copy(value: v); erg given = id(x: again); return given; }} \
         verb main() -> Int {{ return twice(v: 4); }}"
    );
    let model = analyzed(&source).expect("the program is accepted");
    let given = given_to_id(&model);

    assert_eq!(given.len(), 1, "{:?}", given);
    assert!(given[0].resolved_identity().is_some_and(|identity| identity.is_type_parameter()));
    assert!(every_given_type_names_declarations(&model));
}

/// An operator over a participant is reported as what it is: the operator does not apply. The
/// call is not said to lack a type argument.
///
/// REQ-CG-0049, REQ-TYPE-0047, REQ-TYPE-0075
#[test]
fn an_operator_over_a_participant_in_a_generic_call_is_reported_at_the_operator() {
    let bound = "erg p = make(n: 1); erg q = make(n: 2);";
    let addition = "E1025 type mismatch for `operands` in `addition operator`: expected `integer`";
    let negation = "E1025 type mismatch for `operand` in `negation operator`: expected `numeric`";
    let rejected = [
        (POINT, bound, "id(x: dat p + q)", format!("{addition}, found `P`")),
        (POINT, bound, "id(x: (p + q))", format!("{addition}, found `P`")),
        (POINT, bound, "id(x: -p)", format!("{negation}, found `P`")),
        (
            "",
            "erg p = Array[Int, 2](); erg q = Array[Int, 2]();",
            "id(x: dat p + q)",
            format!("{addition}, found `Array[Int,2]`"),
        ),
        (
            "",
            "erg p = Option[Int].Some(1); erg q = Option[Int].None;",
            "id(x: dat p + q)",
            format!("{addition}, found `Option[Int]`"),
        ),
    ];
    for (declared, bound, call, expected) in rejected {
        let source = format!(
            "{declared}{IDENTITY}verb main() -> Int {{ {bound} erg r = {call}; return 0; }}"
        );
        assert_eq!(analyzed(&source).err(), Some(expected), "{call}");
    }
}

/// The copy of a number is a number of the same type, also when an operator computes the
/// operand: `-a` over a number of the type parameter `T` is a value of `T`, and so is its copy.
/// The copy of an operator value had no type, and the program that returns it, binds it or
/// hands it on was rejected.
///
/// REQ-CG-0049, REQ-COPY-0032
#[test]
fn the_copy_of_a_value_that_an_operator_computes_is_a_value_of_the_parameter() {
    let bodies = [
        "return copy(value: -a);",
        "return copy(value: -(-a));",
        "return -copy(value: -a);",
        "erg c: T = copy(value: -a); return c;",
        "erg c = copy(value: -a); return c;",
        "return if true { copy(value: -a) } else { a };",
        "return id(x: copy(value: -a));",
        "return id(x: -copy(value: -a));",
    ];
    for role in ["erg", "abs", "dat"] {
        for body in bodies {
            let source = format!(
                "{IDENTITY}verb f[T: Numeric]({role} a: T) -> T {{ {body} }} \
                 verb main() -> Int {{ return f(a: 3); }}"
            );
            let model = analyzed(&source).unwrap_or_else(|error| panic!("{role}, {body}: {error}"));
            let given = given_to_id(&model);

            assert_eq!(given.len(), body.matches("id(").count(), "{role}, {body}");
            let parameter = |given: &TypeName| {
                given.resolved_identity().is_some_and(|it| it.is_type_parameter())
            };
            assert!(given.iter().all(parameter), "{role}, {body}: {given:?}");
            assert!(every_given_type_names_declarations(&model), "{role}, {body}");
        }
    }
}

/// A binding without a written type has the type of the value that it is given, and an
/// operator computes a value of its operand's type: the binding of `-a` over a number of the
/// type parameter `T` is a value of `T`, with the identity of the parameter, whatever the
/// operand is and wherever the binding goes next. The binding had the name `T` without that
/// identity, and the generic call that took it ended the compiler with "type `T` reached
/// semantic analysis unresolved", in release 0.8.0 as well.
///
/// BUG-0285, REQ-TYPE-0047, REQ-CG-0049
#[test]
fn a_binding_of_a_value_that_an_operator_computes_is_a_value_of_the_parameter() {
    let computed = [
        "-a",
        "(-a)",
        "-(-a)",
        "-id(x: a)",
        "-copy(value: a)",
        "-(if flag { a } else { b })",
        "-(case flag { true => a, false => b, })",
        "if flag { -a } else { -b }",
        "case flag { true => -a, false => -b, }",
    ];
    let bodies = [
        "erg c = COMPUTED; return id(x: c);",
        "erg c = COMPUTED; erg d = c; return id(x: d);",
        "erg c = COMPUTED; erg d = if flag { c } else { a }; return id(x: d);",
        "erg c = COMPUTED; erg d = case flag { true => c, false => a, }; return id(x: d);",
        "erg c = a; loop { erg d = COMPUTED; c = id(x: d); break; } return c;",
    ];
    for role in ["erg", "abs", "dat"] {
        for (value, body) in computed.iter().flat_map(|value| bodies.map(|body| (value, body))) {
            let body = body.replace("COMPUTED", value);
            let source = format!(
                "{IDENTITY}verb f[T: Numeric]({role} a: T, {role} b: T, erg flag: Bool) -> T \
                 {{ {body} }} verb main() -> Int {{ return f(a: 3, b: 2, flag: true); }}"
            );
            let model = analyzed(&source).unwrap_or_else(|error| panic!("{role}, {body}: {error}"));
            let given = given_to_id(&model);

            assert_eq!(given.len(), body.matches("id(").count(), "{role}, {body}");
            let parameter = |given: &TypeName| {
                given.resolved_identity().is_some_and(|it| it.is_type_parameter())
            };
            assert!(given.iter().all(parameter), "{role}, {body}: {given:?}");
            assert!(every_given_type_names_declarations(&model), "{role}, {body}");
        }
    }
}

/// The fault of an operator over a participant is reported where the operator stands, whatever
/// the type of the participant is written with: a declared type, a declared type with type
/// arguments, or a type of the language. An addition points at its first operand and a negation
/// at its operand, and each names the type of what it points at.
/// With type arguments the fault was `E1023`, an unknown type, at the call that takes the
/// operator's value.
///
/// REQ-CG-0049, REQ-TYPE-0047, REQ-TYPE-0075
#[test]
fn an_operator_over_a_participant_is_reported_where_the_operator_stands() {
    let holder = "struct H[T] { item: T, } ";
    let addition = "E1025 type mismatch for `operands` in `addition operator`: expected `integer`";
    let negation = "E1025 type mismatch for `operand` in `negation operator`: expected `numeric`";
    let rejected = [
        (POINT, "erg p = make(n: 1); erg q = make(n: 2);", "id(x: dat p + q)", "p", "`P`"),
        (POINT, "erg p = make(n: 1);", "id(x: -p)", "p", "`P`"),
        (
            holder,
            "erg p = H[Int] { item: 1, }; erg q = H[Int] { item: 1, };",
            "id(x: dat p + q)",
            "p",
            "`H[Int]`",
        ),
        (holder, "erg p = H[Int] { item: 1, };", "id(x: -p)", "p", "`H[Int]`"),
        (
            "",
            "erg p = Array[Int, 2](); erg q = Array[Int, 2]();",
            "id(x: dat p + q)",
            "p",
            "`Array[Int,2]`",
        ),
        ("", "erg p = Array[Int, 2]();", "id(x: -p)", "p", "`Array[Int,2]`"),
        (
            "",
            "erg p = Option[Int].Some(1); erg q = Option[Int].None;",
            "id(x: dat p + q)",
            "p",
            "`Option[Int]`",
        ),
        ("", "erg p = Option[Int].Some(1);", "id(x: -p)", "p", "`Option[Int]`"),
    ];
    for (declared, bound, call, place, found) in rejected {
        let source = format!(
            "{declared}{IDENTITY}verb main() -> Int {{ {bound} erg r = {call}; return 0; }}"
        );
        let operation = if call == "id(x: -p)" { negation } else { addition };
        let fault = format!("{operation}, found {found}");
        assert_eq!(fault_and_place(&source), Some((fault, place.to_owned())), "{bound} {call}");
    }
}
