use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze, validate_stack_limit_backend_target};
use actus::target::TargetSpec;

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("stack_limit fixture should parse"))
}

#[test]
fn rejects_direct_stack_limit_recursion_before_codegen() {
    let error = analyze_source(
        "meta stack_limit(bytes: 256u32) verb recurse() -> Int { recurse(); return 0; }",
    )
    .expect_err("stack_limit recursion must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::StackLimitRecursion));
    assert_eq!(semantic_diagnostic(&error).code(), "E1858");
}

#[test]
fn rejects_mutual_stack_limit_recursion() {
    let error = analyze_source(
        "meta stack_limit(bytes: 256u32) verb first() -> Int { second(); return 0; } meta stack_limit(bytes: 256u32) verb second() -> Int { first(); return 0; }",
    )
    .expect_err("mutual stack_limit recursion must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::StackLimitRecursion));
}

#[test]
fn leaves_non_stack_limited_recursion_to_existing_contracts() {
    let source =
        "verb first() -> Int { second(); return 0; } verb second() -> Int { first(); return 0; }";
    assert!(analyze_source(source).is_ok());
}

#[test]
fn rejects_reachable_unsafe_extern_without_a_stack_claim() {
    let error = analyze_source(
        "unsafe extern \"C\" verb native() -> Int; meta stack_limit(bytes: 256u32) verb main() -> Int { return native(); }",
    )
    .expect_err("stack_limit must require a native claim");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::MissingStackLimitClaim { ref callee } if callee == "native"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1861");
}

#[test]
fn accepts_reachable_unsafe_extern_with_a_stack_claim() {
    let source = "meta stack_limit(bytes: 128u32) unsafe extern \"C\" verb native() -> Int; meta stack_limit(bytes: 256u32) verb main() -> Int { return native(); }";
    assert!(analyze_source(source).is_ok());
}

#[test]
fn rejects_stack_limit_on_unverified_backend_target_pairs() {
    let source = "meta stack_limit(bytes: 256u32) verb main() -> Int { return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("stack_limit target fixture should parse");
    let target = TargetSpec::parse("x86_64-unknown-linux-gnu").expect("target should parse");
    let error = validate_stack_limit_backend_target(&program, &target, "cranelift")
        .expect_err("Cranelift must not claim stack_limit support");
    assert!(matches!(error.kind, SemanticErrorKind::UnsupportedStackLimitTarget { .. }));
    assert_eq!(semantic_diagnostic(&error).code(), "E1863");
}

#[test]
fn rejects_stack_limit_with_open_dynamic_dispatch() {
    let error = analyze_source(
        "role Writer { verb write(abs self: Self) -> Int; } meta stack_limit(bytes: 256u32) verb send(abs writer: dynamic Writer) -> Int { return write(self: abs writer); }",
    )
    .expect_err("stack_limit must reject an open dynamic dispatch set");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::OpenStackLimitDispatch { ref method } if method == "write"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1862");
}

#[test]
fn accepts_stack_limit_with_closed_dynamic_dispatch() {
    let source = "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return self.value; } } meta stack_limit(bytes: 256u32) verb send(abs writer: dynamic Writer) -> Int { return write(self: abs writer); }";
    analyze_source(source).expect("a closed dynamic dispatch set should be accepted");
}

#[test]
fn the_unsupported_stack_limit_target_error_points_at_the_declaration() {
    let source = "verb first() -> Int { return 1; } meta stack_limit(bytes: 256u32) verb main() -> Int { return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("fixture should parse");
    let target = TargetSpec::parse("aarch64-unknown-linux-gnu").expect("target should parse");
    let error = validate_stack_limit_backend_target(&program, &target, "llvm")
        .expect_err("llvm does not prove stack_limit for aarch64");
    assert!(error.span.start > 0, "the error must not carry the empty span 0..0");
    assert!(source[error.span.start..].starts_with("verb main"));
}

const TWO_ROLES: &str = "struct File { value: Int, } \
    role Writer { verb write(abs self: Self) -> Int; } \
    role Logger { verb write(abs self: Self) -> Int; } \
    perform Logger for File { verb write(abs self: File) -> Int { return self.value; } } ";
const DYNAMIC_WRITER: &str = "meta stack_limit(bytes: 256u32) \
    verb send(abs writer: dynamic Writer) -> Int { return write(self: abs writer); }";

#[test]
fn rejects_dynamic_dispatch_when_only_another_role_performs_the_method() {
    let error = analyze_source(&format!("{TWO_ROLES}{DYNAMIC_WRITER}"))
        .expect_err("a perform of Logger must not close the dispatch set of Writer");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::OpenStackLimitDispatch { ref method } if method == "write"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1862");
}

#[test]
fn accepts_dynamic_dispatch_when_the_called_role_performs_the_method() {
    let source = format!(
        "{TWO_ROLES}perform Writer for File {{ verb write(abs self: File) -> Int {{ return 1; }} }} {DYNAMIC_WRITER}"
    );
    analyze_source(&source).expect("the performance of Writer closes the dispatch set");
}

fn stack_limit_target_check(
    target: &str,
    backend: &str,
) -> Result<(), actus::semantic::SemanticError> {
    let source = "meta stack_limit(bytes: 256u32) verb main() -> Int { return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("stack_limit target fixture should parse");
    let target = TargetSpec::parse(target).expect("target should parse");
    validate_stack_limit_backend_target(&program, &target, backend)
}

/// REQ-EFF-0012
#[test]
fn rejects_stack_limit_for_every_target_until_its_frames_are_compared() {
    for target in ["thumbv7em-none-eabihf", "thumbv7em-none-eabi", "x86_64-unknown-linux-gnu"] {
        let error = stack_limit_target_check(target, "llvm")
            .expect_err("no frame is compared with the limit");
        assert_eq!(semantic_diagnostic(&error).code(), "E1863", "{target}");
    }
}

#[test]
fn rejects_stack_limit_for_an_unsupported_target_and_for_cranelift_on_cortex_m() {
    for (target, backend) in
        [("aarch64-unknown-linux-gnu", "llvm"), ("thumbv7em-none-eabihf", "cranelift")]
    {
        let error = stack_limit_target_check(target, backend)
            .expect_err("an unproven backend and target pair must be rejected");
        assert_eq!(semantic_diagnostic(&error).code(), "E1863");
    }
}
