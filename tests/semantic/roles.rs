use actus::diagnostics::semantic_diagnostic;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    ArgumentRoleSource, ReceiverCallTarget, RoleMethodError, SemanticErrorKind, SemanticModel,
    analyze,
};

fn analyze_source(source: &str) -> Result<SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

const VALID_WRITER: &str = "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return 1; } }";

#[test]
fn validates_a_performance_against_its_role_contract() {
    analyze_source(VALID_WRITER).expect("matching role performance should pass");
}

#[test]
fn requires_role_and_performance_effect_contracts_to_match() {
    let valid = "struct File { value: Int, } role Writer { meta effect(\"filesystem\") verb write(abs self: Self) -> Int; } perform Writer for File { meta effect(\"filesystem\") verb write(abs self: File) -> Int { return 1; } }";
    analyze_source(valid).expect("matching role and implementation effects should pass");

    let pure = "struct File { value: Int, } role Writer { meta effect(\"filesystem\") verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return 1; } }";
    analyze_source(pure)
        .expect("a pure implementation may satisfy an effect-bearing role contract");

    let bounded = "struct File { value: Int, } role Writer { meta effect(\"filesystem\", \"blocking\") verb write(abs self: Self) -> Int; } perform Writer for File { meta effect(\"filesystem\") verb write(abs self: File) -> Int { return 1; } }";
    analyze_source(bounded)
        .expect("an implementation may use a strict subset of the role effect contract");

    let extra = "struct File { value: Int, } role Writer { meta effect(\"filesystem\") verb write(abs self: Self) -> Int; } perform Writer for File { meta effect(\"filesystem\", \"blocking\") verb write(abs self: File) -> Int { return 1; } }";
    let error = analyze_source(extra).expect_err("implementation-only effects must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RoleMethod(RoleMethodError::EffectMismatch { role, method, .. })
            if role == "Writer" && method == "write"
    ));
}

#[test]
fn requires_role_and_performance_capability_contracts_to_match() {
    let valid = "struct File { value: Int, } role Writer { meta capability(\"posix.cloexec\") verb write(abs self: Self) -> Int; } perform Writer for File { meta capability(\"posix.cloexec\") verb write(abs self: File) -> Int { return 1; } }";
    analyze_source(valid).expect("matching role and implementation capabilities should pass");

    let extra = "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { meta capability(\"posix.cloexec\") verb write(abs self: File) -> Int { return 1; } }";
    let error = analyze_source(extra).expect_err("implementation-only capabilities must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RoleMethod(RoleMethodError::CapabilityMismatch { ref role, ref method, .. })
            if role == "Writer" && method == "write"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1133");
}

#[test]
fn requires_role_and_performance_deterministic_contracts_to_match() {
    let valid = "struct File { value: Int, } role Writer { meta deterministic verb write(abs self: Self) -> Int; } perform Writer for File { meta deterministic verb write(abs self: File) -> Int { return self.value; } }";
    analyze_source(valid).expect("matching deterministic contracts should pass");

    let missing = "struct File { value: Int, } role Writer { meta deterministic verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return self.value; } }";
    let error = analyze_source(missing)
        .expect_err("an implementation must preserve a deterministic role contract");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RoleMethod(RoleMethodError::DeterministicMismatch { ref role, ref method })
            if role == "Writer" && method == "write"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1136");
}

#[test]
fn requires_role_and_performance_must_use_contracts_to_match() {
    let valid = "struct File { value: Int, } role Writer { meta must_use(\"inspect the write result\") verb write(abs self: Self) -> Int; } perform Writer for File { meta must_use(\"inspect the write result\") verb write(abs self: File) -> Int { return 1; } } verb main() -> Int { erg file = File { value: 1, }; abs view = ref file; return write(self: abs view); }";
    analyze_source(valid).expect("matching role and implementation must-use contracts should pass");

    let missing = "struct File { value: Int, } role Writer { meta must_use(\"inspect the write result\") verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return 1; } }";
    let error =
        analyze_source(missing).expect_err("missing implementation must-use contract must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RoleMethod(RoleMethodError::MustUseMismatch { ref role, ref method, .. })
            if role == "Writer" && method == "write"
    ));
    assert_eq!(semantic_diagnostic(&error).code(), "E1123");

    let extra = "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { meta must_use(\"inspect the write result\") verb write(abs self: File) -> Int { return 1; } }";
    let error = analyze_source(extra).expect_err("implementation-only must-use contract must fail");
    assert!(matches!(
        error.kind,
        SemanticErrorKind::RoleMethod(RoleMethodError::MustUseMismatch { ref role, ref method, .. })
            if role == "Writer" && method == "write"
    ));
}

#[test]
fn accepts_zero_sized_structs_and_marker_roles() {
    analyze_source(
        "struct Marker { } role MarkerRole { } perform MarkerRole for Marker { } verb main() -> Int { return 0; }",
    )
    .expect("empty structs and marker roles have explicit language meaning");
}

#[test]
fn rejects_duplicate_roles_and_role_methods() {
    let duplicate_role = analyze_source(
        "role Writer { verb write(abs self: Self); } role Writer { verb read(abs self: Self); }",
    )
    .expect_err("duplicate roles must fail");
    assert!(
        matches!(duplicate_role.kind, SemanticErrorKind::DuplicateRoleName { name } if name == "Writer")
    );

    let duplicate_method =
        analyze_source("role Writer { verb write(abs self: Self); verb write(abs self: Self); }")
            .expect_err("duplicate role methods must fail");
    assert!(
        matches!(duplicate_method.kind, SemanticErrorKind::DuplicateRoleMethod { role, method } if role == "Writer" && method == "write")
    );
}

#[test]
fn rejects_unknown_roles_and_missing_methods() {
    let unknown = analyze_source(
        "perform Missing for Int { verb write(abs self: Int) -> Int { return 0; } }",
    )
    .expect_err("unknown roles must fail");
    assert!(matches!(unknown.kind, SemanticErrorKind::UnknownRole { name } if name == "Missing"));

    let missing = analyze_source("struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; verb flush(abs self: Self); } perform Writer for File { verb write(abs self: File) -> Int { return 0; } }")
        .expect_err("incomplete performances must fail");
    assert!(
        matches!(missing.kind, SemanticErrorKind::MissingRoleMethod { role, method } if role == "Writer" && method == "flush")
    );
}

#[test]
fn rejects_mismatched_and_implicit_performance_receivers() {
    let mismatch = analyze_source("struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(erg self: File) -> Int { return 0; } }")
        .expect_err("receiver role mismatches must fail");
    assert!(
        matches!(mismatch.kind, SemanticErrorKind::RoleMethod(RoleMethodError::Mismatch { role, method }) if role == "Writer" && method == "write")
    );

    let invalid_receiver = analyze_source("role Writer { verb write(abs stream: Int); }")
        .expect_err("role methods need an explicit self receiver");
    assert!(
        matches!(invalid_receiver.kind, SemanticErrorKind::InvalidRoleReceiver { role, method } if role == "Writer" && method == "write")
    );
}

#[test]
fn resolves_performance_calls_and_records_the_performed_method() {
    let model = analyze_source(
        "struct File { value: Int, } role Writer { verb write(abs self: Self) -> Int; } perform Writer for File { verb write(abs self: File) -> Int { return 1; } } verb main() -> Int { erg source = File { value: 1, }; abs file = ref source; return write(self: abs file); }",
    )
    .expect("performed method calls should resolve");
    assert_eq!(model.receiver_calls.len(), 1);
    assert_eq!(model.receiver_calls[0].role, "Writer");
    assert_eq!(model.receiver_calls[0].callee, "write");
    let target = &model.receiver_calls[0].target;
    assert!(matches!(target, ReceiverCallTarget::Performed(performer) if performer.name == "File"));
}

#[test]
fn resolves_dat_receivers_and_moves_the_receiver_owner() {
    let model = analyze_source(
        "struct File { value: Int, } role Consumer { verb consume(dat self: Self); } perform Consumer for File { verb consume(dat self: File) { } } verb main() { erg file = File { value: 1, }; consume(self: dat file); }",
    )
    .expect("performed dat receiver should resolve");
    assert_eq!(model.receiver_calls[0].role, "Consumer");
    assert!(matches!(model.bindings[0].ownership, actus::semantic::OwnershipState::Moved));
}

/// REQ-OWN-0059, REQ-VIEW-0083
#[test]
fn infers_abs_role_only_for_an_abs_binding() {
    let model = analyze_source(
        "verb read(abs value: Int) -> Int { return 0; } verb main() -> Int { erg source = 41; abs view = ref source; return read(value: view); }",
    )
    .expect("an abs binding has one safe read-only role");
    let fact = model.argument_roles.last().expect("call role fact");
    assert_eq!(fact.callee, "read");
    assert_eq!(fact.parameter, "value");
    assert_eq!(fact.role, actus::ast::Role::Abs);
    assert_eq!(fact.source, ArgumentRoleSource::Inferred);
}

/// REQ-VIEW-0084
#[test]
fn infers_ins_role_only_for_an_ins_binding_and_resumes_it() {
    let model = analyze_source(
        "verb update(ins value: Int) { value += 1; } verb main() -> Int { erg v: Int = 0; forward(value: ins v); return 0; } verb forward(ins value: Int) { update(value: value); }",
    )
    .expect("an ins parameter has one safe exclusive-loan role");
    let fact = model.argument_roles.last().expect("call role fact");
    assert_eq!(fact.role, actus::ast::Role::Ins);
    assert_eq!(fact.source, ArgumentRoleSource::Inferred);
    assert!(matches!(
        model.bindings.last().expect("value binding").access,
        actus::semantic::AccessState::Mutable
    ));
}

/// REQ-OWN-0060, REQ-OWN-0063, REQ-VIEW-0083, REQ-VIEW-0084, REQ-COPY-0028
#[test]
fn rejects_inference_for_mutable_and_owned_bindings() {
    let mutable = analyze_source(
        "verb read(abs value: Int) { } verb main() { erg value = 1; read(value: value); }",
    )
    .expect("a scalar is a value that `abs` reads without a role");
    assert!(mutable.argument_roles.is_empty(), "an erg binding is not inferred as abs");

    let owned = analyze_source(
        "verb update(ins value: Int) { } verb main() { erg value = 1; update(value: value); }",
    )
    .expect_err("an erg binding must not be inferred as ins");
    assert!(matches!(owned.kind, SemanticErrorKind::InvalidArgumentRole { .. }));
}

/// REQ-OWN-0059, REQ-OWN-0060, REQ-OWN-0061, REQ-OWN-0063
#[test]
fn rejects_inference_for_buffers_and_external_calls() {
    let buffer = analyze_source(
        "verb update(ins value: Buffer) { } verb forward(ins value: Buffer) { update(value: value); } verb main() { }",
    )
    .expect_err("buffer inference must remain explicit");
    assert!(matches!(buffer.kind, SemanticErrorKind::InvalidArgumentRole { .. }));

    let external = analyze_source(
        "unsafe extern \"C\" verb update(ins value: Int); verb forward(ins value: Int) { update(value: value); } verb main() { }",
    )
    .expect_err("external ABI calls must not infer ownership roles");
    assert!(matches!(external.kind, SemanticErrorKind::InvalidArgumentRole { .. }));

    let aggregate = analyze_source(
        "struct Packet { value: Int, } verb inspect(abs value: Packet) { } verb main() { erg value = Packet { value: 1, }; inspect(value: value); }",
    )
    .expect_err("aggregate inference must remain explicit");
    assert!(matches!(aggregate.kind, SemanticErrorKind::InvalidArgumentRole { .. }));

    let dat = analyze_source(
        "verb inspect(abs value: Int) { } verb main(dat value: Int) { inspect(value: value); }",
    )
    .expect("a scalar is a value that `abs` reads without a role (REQ-COPY-0028)");
    assert!(dat.argument_roles.is_empty(), "dat bindings are not inferred as abs");
}

/// REQ-OWN-0059, REQ-OWN-0061, REQ-OWN-0063
#[test]
fn a_role_method_is_not_inferred_beside_a_verb_of_its_name() {
    let types = "struct A { n: Int, } struct B { n: Int, } role Adder { verb add(abs self: Self, ins k: Int); } perform Adder for A { verb add(abs self: A, ins k: Int) { k = k + self.n; } }";
    let calls = [
        ("performed", "verb go(abs a: A, ins k: Int) { add(self: abs a, k: @k); }"),
        ("bound", "verb go[T: Adder](abs a: T, ins k: Int) { add(self: abs a, k: @k); }"),
        ("dynamic", "verb go(abs a: dynamic Adder, ins k: Int) { add(self: abs a, k: @k); }"),
    ];
    let verbs =
        ["", "verb add(abs self: B, ins k: Int) { }", "verb add() -> Bool { return true; }"];
    for (form, call) in calls {
        for verb in verbs {
            let written = format!("{types} {verb} {}", call.replace('@', "ins "));
            analyze_source(&written).unwrap_or_else(|error| panic!("{form}: {error:?}"));
            let omitted = format!("{types} {verb} {}", call.replace('@', ""));
            let error = analyze_source(&omitted).expect_err(form);
            assert_eq!(semantic_diagnostic(&error).code(), "E1016", "{form} beside `{verb}`");
        }
    }
}

/// REQ-VIEW-0083
#[test]
fn preserves_inferred_roles_across_branch_loop_and_cleanup_boundaries() {
    let model = analyze_source(
        "verb observe(abs value: Int) { } verb main() { erg source = 1; if true { { abs view = ref source; observe(value: view); } } loop { break; } }",
    )
    .expect("inferred abs role should survive branch and loop cleanup planning");
    assert!(model.argument_roles.iter().any(|fact| fact.source == ArgumentRoleSource::Inferred));
}

/// REQ-OWN-0062
#[test]
fn records_explicit_roles_without_rewriting_them() {
    let model = analyze_source(
        "verb read(abs value: Int) -> Int { return 0; } verb main() -> Int { erg source = 1; abs value = ref source; return read(value: abs value); }",
    )
    .expect("explicit abs role should remain valid");
    let fact = model.argument_roles.last().expect("call role fact");
    assert_eq!(fact.source, ArgumentRoleSource::Explicit);
}

const INS_SCALAR_LOCAL: &str = "verb main() -> Int { ins value = 0; return 0; }";
const INS_ARENA_LOCAL: &str = "struct Node { value: Int, } verb main() -> Int { erg arena: Arena[128] = Arena[128](); ins node = place(arena: ins arena, value: Node { value: 1, }); return 0; }";

fn invalid_binding_role(source: &str) -> (String, String) {
    let error = analyze_source(source).expect_err("an `ins` local binding must be rejected");
    match error.kind {
        SemanticErrorKind::InvalidBindingRole { name, role } => (name, role),
        other => panic!("expected InvalidBindingRole, found {other:?}"),
    }
}

/// REQ-VIEW-0090
#[test]
fn rejects_a_scalar_local_declared_with_the_ins_role() {
    assert_eq!(invalid_binding_role(INS_SCALAR_LOCAL), ("value".to_owned(), "ins".to_owned()));
}

/// REQ-VIEW-0090
#[test]
fn rejects_an_arena_reference_local_declared_with_the_ins_role() {
    assert_eq!(invalid_binding_role(INS_ARENA_LOCAL), ("node".to_owned(), "ins".to_owned()));
}

/// REQ-VIEW-0090
#[test]
fn rejects_an_ins_local_in_a_nested_block() {
    let nested = "verb main() -> Int { if true { { ins inner = 1; } } return 0; }";
    assert_eq!(invalid_binding_role(nested), ("inner".to_owned(), "ins".to_owned()));
}

/// REQ-VIEW-0090
#[test]
fn explains_in_role_terms_why_an_ins_local_is_rejected() {
    let error = analyze_source(INS_SCALAR_LOCAL).expect_err("rejected");
    let diagnostic = semantic_diagnostic(&error);
    assert_eq!(diagnostic.code(), "E1151");
    assert!(diagnostic.message().contains("lent for one call"), "{}", diagnostic.message());
    assert!(diagnostic.message().contains("`erg`"), "{}", diagnostic.message());
}

/// REQ-VIEW-0090
#[test]
fn still_accepts_ins_parameters_and_call_site_ins_arguments() {
    analyze_source(
        "verb bump(ins value: Int) { value += 1; } verb relay(ins value: Int) { bump(value: ins value); } verb main() -> Int { erg v: Int = 0; relay(value: ins v); return v; }",
    )
    .expect("`ins` stays valid on parameters and at call sites");
}

/// The roles inferred for the calls of `read` in `source`, with the parameter they fill.
fn inferred_read_roles(source: &str) -> Vec<(String, actus::ast::Role)> {
    let model = analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    model
        .argument_roles
        .iter()
        .filter(|fact| fact.callee == "read" && fact.source == ArgumentRoleSource::Inferred)
        .map(|fact| (fact.parameter.clone(), fact.role.clone()))
        .collect()
}

const READ: &str = "verb read(abs value: Int) -> Int { return 0; } ";
const READ_MAIN: &str =
    "verb main() -> Int { erg source = 41; abs view = ref source; return read(value: view); } ";

/// REQ-OWN-0064
#[test]
fn role_inference_gives_the_same_role_whatever_surrounds_the_call() {
    let expected = vec![("value".to_owned(), actus::ast::Role::Abs)];
    for (label, source) in [
        ("signature first", format!("{READ}{READ_MAIN}")),
        ("caller first", format!("{READ_MAIN}{READ}")),
        (
            "unrelated declarations",
            format!(
                "struct Unrelated {{ count: Int, }} enum Mode {{ On, Off, }} verb other(ins value: Int) {{ }} {READ}{READ_MAIN}"
            ),
        ),
        (
            "inside a branch",
            format!(
                "{READ}verb main() -> Int {{ erg source = 41; abs view = ref source; if true {{ return read(value: view); }} return 0; }}"
            ),
        ),
        (
            "inside a loop",
            format!(
                "{READ}verb main() -> Int {{ erg source = 41; abs view = ref source; loop {{ erg n: Int = read(value: view); break; }} return 0; }}"
            ),
        ),
        (
            "after other owners changed state",
            format!(
                "{READ}verb main() -> Int {{ erg data = Buffer[2]; drop(data); erg source = 41; abs view = ref source; return read(value: view); }}"
            ),
        ),
    ] {
        assert_eq!(inferred_read_roles(&source), expected, "{label}");
    }
    let source = format!("{READ}{READ_MAIN}");
    let first = analyze_source(&source).expect("accepted").argument_roles;
    let second = analyze_source(&source).expect("accepted").argument_roles;
    assert_eq!(first, second, "two analyses of one program infer the same roles");
}

/// REQ-OWN-0064, REQ-COPY-0028
#[test]
fn role_inference_changes_with_the_signature_the_binding_role_and_the_expression_shape() {
    for (label, source, expected) in [
        ("an abs binding for an abs parameter", format!("{READ}{READ_MAIN}"), "accepted"),
        (
            "the signature asks for ins",
            "verb read(ins value: Int) -> Int { return 0; } verb main() -> Int { erg source = 41; abs view = ref source; return read(value: view); }".to_owned(),
            "E1016",
        ),
        (
            "the binding is an erg owner",
            format!("{READ}verb main() -> Int {{ erg view = 41; return read(value: view); }}"),
            "accepted",
        ),
        (
            "the expression is grouped",
            format!("{READ}verb main() -> Int {{ erg source = 41; abs view = ref source; return read(value: (view)); }}"),
            "accepted",
        ),
    ] {
        let found = match analyze_source(&source) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => semantic_diagnostic(&error).code().to_owned(),
        };
        assert_eq!(found, expected, "{label}");
    }
}

/// REQ-TYPE-0032
#[test]
fn the_receiver_of_a_performed_method_is_the_type_of_the_perform() {
    let program = |performed: &str| {
        format!(
            "struct File {{ value: Int, }} struct Row[T] {{ value: T, }} \
             role Writer {{ verb write(abs self: Self) -> Int; }} {performed} \
             verb main() -> Int {{ return 0; }}"
        )
    };
    let write = |target: &str, receiver: &str| {
        program(&format!(
            "perform Writer for {target} {{ verb write(abs self: {receiver}) -> Int {{ return 1; }} }}"
        ))
    };
    let end = |target: &str, receiver: &str| {
        program(&format!("perform Drop for {target} {{ verb drop(ins self: {receiver}) {{ }} }}"))
    };
    for (target, receiver) in
        [("File", "Self"), ("File", "Row[Int]"), ("Row[Int]", "Row[u8]"), ("Row[Int]", "Self")]
    {
        for source in [write(target, receiver), end(target, receiver)] {
            let error = analyze_source(&source).expect_err(&source);
            assert!(
                matches!(&error.kind, SemanticErrorKind::RoleMethod(RoleMethodError::PerformedReceiver { target: expected, found, .. }) if expected == target && found == receiver),
                "{source}: {error:?}"
            );
        }
        for source in [write(target, target), end(target, target)] {
            analyze_source(&source).expect("the type of the perform is accepted");
        }
    }
}
