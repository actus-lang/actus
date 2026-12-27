use actus::ast::{DispatchMode, Role, TopLevelDecl};
use actus::lexer::{TokenKind, scan};
use actus::parser::{ParseErrorKind, parse};

#[test]
fn parses_role_method_contracts_with_receiver_roles() {
    let (tokens, errors) =
        scan("role Writer { verb write(abs self: Self, dat bytes: Buffer) -> Int; }");
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("role declaration should parse");

    let TopLevelDecl::Role(role) = &program.declarations[0] else { panic!("expected role") };
    assert_eq!(role.name, "Writer");
    assert_eq!(role.methods.len(), 1);
    assert_eq!(role.methods[0].params[0].role, Role::Abs);
    assert_eq!(role.methods[0].params[1].role, Role::Dat);
}

#[test]
fn parses_performance_for_a_target_type() {
    let (tokens, errors) = scan(
        "role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return 0; } }",
    );
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("performance declaration should parse");

    let TopLevelDecl::Perform(performance) = &program.declarations[1] else {
        panic!("expected performance")
    };
    assert_eq!(performance.role_name, "Writer");
    assert_eq!(performance.target.name, "File");
    assert_eq!(performance.methods[0].name, "write");
}

#[test]
fn parses_qualified_performance_role_names() {
    let (tokens, errors) = scan(
        "role Reader { verb read(ins self: Self) -> Int; } perform io::Reader for File { verb read(ins self: File) -> Int { return 0; } }",
    );
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("qualified performance role should parse");

    let TopLevelDecl::Perform(performance) = &program.declarations[1] else {
        panic!("expected performance")
    };
    assert_eq!(performance.role_name, "io::Reader");
}

#[test]
fn parses_dynamic_dispatch_parameter_type() {
    let (tokens, errors) = scan(
        "role Writer { verb write(abs self: Self) -> Int; } \
         verb send(abs writer: dynamic Writer, abs bytes: Buffer) -> Int { return 0; }",
    );
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("dynamic parameter should parse");

    let TopLevelDecl::Verb(verb) = &program.declarations[1] else { panic!("expected verb") };
    assert_eq!(verb.params[0].dispatch, DispatchMode::Dynamic);
    assert_eq!(verb.params[0].ty.name, "Writer");
    assert_eq!(verb.params[1].dispatch, DispatchMode::Static);
}

/// A verb of a `perform` block is an action of its performer: like a verb of a role it has no type
/// parameters, whether the role declares it or not. A free verb may have them.
/// REQ-PARSE-0008
/// GitHub issue #411
#[test]
fn a_verb_of_a_role_or_of_a_performance_has_no_type_parameters() {
    let blocks = [
        "role See { verb NAME(abs self: Self) -> Int; }",
        "perform See for Page { verb NAME(abs self: Page) -> Int { return 4; } }",
        "open perform See for Page { verb NAME(abs self: Page) -> Int { return 4; } }",
        "perform See for Hold[Page] { verb NAME(dat k: Int) -> Int { return k; } }",
        "perform See for Page { verb first() { } meta must_use(\"why\") verb NAME() -> Int { return 4; } }",
        "perform Drop for Page { verb drop(ins self: Page) { } verb NAME(abs self: Page) { } }",
        "perform Drop for Page { verb NAME(ins self: Page) { } }",
    ];
    let bracket = ParseErrorKind::UnexpectedToken {
        expected: "`(`".to_owned(),
        found: TokenKind::LeftBracket,
    };
    let free = "verb NAME(abs page: Page) -> Int { return 4; }";
    for parameters in ["[T]", "[T: See]", "[T, U]", "[N: Usize]", "[Boxed]", "[]"] {
        for block in blocks {
            let plain = block.replace("NAME", "see");
            parse(scan(&plain).0).expect(&plain);
            let generic = block.replace("NAME", &format!("see{parameters}"));
            let error = parse(scan(&generic).0).expect_err(&generic);
            assert_eq!(error.kind, bracket, "{generic}");
            assert_eq!(generic.find("see["), Some(error.span.start - 3), "{generic}");
        }
        if parameters != "[Boxed]" {
            let free = free.replace("NAME", &format!("see{parameters}"));
            parse(scan(&free).0).expect(&free);
        }
    }
}
