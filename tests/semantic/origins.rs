use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{Origin, SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

/// REQ-VIEW-0057, REQ-VIEW-0058, REQ-VIEW-0062, REQ-VIEW-0072
#[test]
fn accepts_direct_and_derived_single_origin_returns() {
    let direct = analyze_source("verb view(abs input: Buffer) -> abs Buffer { return input; }")
        .expect("direct abs return should preserve its source");
    assert!(
        direct
            .expression_origins
            .iter()
            .any(|record| { record.origin == Origin::AbsParameter { parameter_index: 0 } })
    );

    analyze_source(
        "struct Packet { field: Buffer, } verb view(abs self: Packet) -> abs Buffer { return self.field; }",
    )
    .expect("field derivation should preserve its source origin");

    analyze_source(
        "verb inner(abs input: Buffer) -> abs Buffer { return input; } verb outer(abs input: Buffer) -> abs Buffer { return inner(input: abs input); }",
    )
    .expect("nested view calls should preserve their root origin");

    analyze_source("verb view(abs input: Buffer) -> abs Buffer { return raw_slice(buffer: abs input, start: 0, length: 1); }")
        .expect("raw_slice should preserve its receiver origin");
}

/// REQ-VIEW-0057, REQ-VIEW-0059, REQ-VIEW-0060, REQ-VIEW-0061
#[test]
fn counts_only_non_scalar_abs_parameters_as_origins() {
    let error = analyze_source("verb bad(abs number: Int) -> abs Int { return number; }")
        .expect_err("scalar abs parameters are not view origins");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidAbsReturnOrigin { .. }));

    let error = analyze_source(
        "verb bad(abs left: Buffer, abs right: Buffer) -> abs Buffer { return left; }",
    )
    .expect_err("multiple abs sources must be rejected");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidAbsReturnOrigin { .. }));
}

/// REQ-VIEW-0027, REQ-VIEW-0059, REQ-VIEW-0063, REQ-VIEW-0064
#[test]
fn rejects_local_temporary_and_unknown_view_calls() {
    let temporary = analyze_source(
        "verb bad(abs input: Buffer) -> abs Buffer { erg temporary = Buffer[4]; return temporary; }",
    )
    .expect_err("a local owner cannot be returned as an abs view");
    assert!(
        matches!(temporary.kind, SemanticErrorKind::InvalidAbsReturnOrigin { reason } if reason.contains("no abs parameter"))
    );

    let unknown =
        analyze_source("verb bad(abs input: Buffer) -> abs Buffer { return unknown_view(input); }")
            .expect_err("an unknown call cannot establish view provenance");
    assert!(
        matches!(unknown.kind, SemanticErrorKind::UnknownVerb { name } if name == "unknown_view")
    );
}

/// REQ-VIEW-0057, REQ-VIEW-0059, REQ-VIEW-0061, REQ-VIEW-0064
#[test]
fn rejects_multiple_origins_from_an_abs_return_call() {
    let error = analyze_source(
        "extern \"C\" verb combine(abs left: Buffer, abs right: Buffer) -> abs Buffer; verb outer(abs input: Buffer, abs other: Buffer) -> abs Buffer { return combine(left: abs input, right: abs other); }",
    )
    .expect_err("multiple view roots must not be returned");
    assert!(matches!(error.kind, SemanticErrorKind::InvalidAbsReturnOrigin { .. }));
}

/// REQ-VIEW-0066, REQ-VIEW-0070, REQ-OWN-0055, REQ-CLEAN-0063
#[test]
fn propagates_a_returned_view_into_the_caller_scope() {
    let model = analyze_source(
        "extern \"C\" verb sub_slice(abs input: Buffer) -> abs Buffer; verb main() -> Int { erg buffer = Buffer[8]; abs view = ref sub_slice(input: abs buffer); return 0; }",
    )
    .expect("a returned view should freeze its caller owner");
    assert_eq!(model.borrows.len(), 1);
    assert!(model.cleanup_plans.iter().any(|plan| {
        plan.actions
            .iter()
            .any(|action| matches!(action, actus::semantic::CleanupAction::EndBorrow { .. }))
    }));
    let buffer = model.bindings.iter().find(|binding| binding.name == "buffer").unwrap();
    assert_eq!(buffer.access, actus::semantic::AccessState::Mutable);
}

/// REQ-VIEW-0071
#[test]
fn thaws_the_source_after_a_nested_view_scope() {
    let model = analyze_source(
        "extern \"C\" verb sub_slice(abs input: Buffer) -> abs Buffer; verb main() -> Int { erg buffer = Buffer[8]; { abs view = ref sub_slice(input: abs buffer); } drop(buffer); return 0; }",
    )
    .expect("the source should thaw after the view scope");
    let buffer = model.bindings.iter().find(|binding| binding.name == "buffer").unwrap();
    assert_eq!(buffer.ownership, actus::semantic::OwnershipState::Dropped);
    assert_eq!(buffer.access, actus::semantic::AccessState::Mutable);
}

/// REQ-VIEW-0069
#[test]
fn rejects_owner_move_and_drop_while_a_returned_view_is_live() {
    let moved = analyze_source(
        "extern \"C\" verb sub_slice(abs input: Buffer) -> abs Buffer; verb consume(dat input: Buffer) { drop(input); } verb main() -> Int { erg buffer = Buffer[8]; abs view = ref sub_slice(input: abs buffer); consume(input: dat buffer); return 0; }",
    )
    .expect_err("a frozen source cannot be moved");
    assert!(matches!(moved.kind, SemanticErrorKind::MoveFrozen { .. }));

    let dropped = analyze_source(
        "extern \"C\" verb sub_slice(abs input: Buffer) -> abs Buffer; verb main() -> Int { erg buffer = Buffer[8]; abs view = ref sub_slice(input: abs buffer); drop(buffer); return 0; }",
    )
    .expect_err("a frozen source cannot be dropped");
    assert!(matches!(dropped.kind, SemanticErrorKind::DropFrozen { .. }));
}

/// A verb whose receiver is `abs` and which returns a view of it (`-> abs`),
/// and one with the same receiver that returns a new owner.
const PACKET_VERBS: &str = "struct Packet { erg data: Buffer, } \
verb data_view(abs self: Packet) -> abs Buffer { return self.data; } \
verb data_copy(abs self: Packet) -> Buffer { erg out: Buffer = Buffer[1]; out[0] = self.data[0]; return out; } ";

/// REQ-VIEW-0065
#[test]
fn a_verb_on_an_abs_receiver_preserves_its_origin_only_when_declared_to_return_abs() {
    let returned = |callee: &str| {
        analyze_source(&format!(
            "{PACKET_VERBS}verb outer(abs input: Packet) -> abs Buffer {{ return {callee}(self: abs input); }}"
        ))
    };
    returned("data_view").expect("a verb declared `-> abs` returns a view of its receiver");
    let error = returned("data_copy")
        .expect_err("a verb not declared `-> abs` does not return a view of its `abs` receiver");
    assert!(
        matches!(&error.kind, SemanticErrorKind::InvalidAbsReturnOrigin { reason } if reason.contains("no abs parameter")),
        "{error:?}"
    );
}

/// REQ-VIEW-0065
#[test]
fn only_a_view_returned_by_a_verb_declared_to_return_abs_freezes_the_receiver_owner() {
    let dropped_while_held = |callee: &str| {
        analyze_source(&format!(
            "{PACKET_VERBS}verb main() -> Int {{ erg p = Packet {{ data: Buffer[2], }}; \
             abs v = ref {callee}(self: abs p); drop(p); return v[0]; }}"
        ))
    };
    dropped_while_held("data_copy")
        .expect("the result of a verb not declared `-> abs` has no origin in `p`");
    let error = dropped_while_held("data_view").expect_err("a view of `p` freezes it");
    assert!(matches!(error.kind, SemanticErrorKind::DropFrozen { .. }), "{error:?}");
}
