use actus::ast::Role;
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{CleanupAction, RoleMethodError, SemanticErrorKind, analyze};

fn analyze_source(
    source: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

/// REQ-CLEAN-0005, REQ-CLEAN-0007
#[test]
fn registers_drop_contract_and_plans_owned_cleanup() {
    let source = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { println(int: self.value); } } verb main() -> Int { erg counter = Counter { value: 7, }; return 0; }";
    let model = analyze_source(source).expect("drop contract should be valid");
    assert_eq!(model.drop_types, vec!["Counter"]);
    assert!(model.cleanup_plans.iter().any(|plan| {
        plan.actions.iter().any(|action| matches!(action, CleanupAction::DropBinding { binding_index } if *binding_index == 0))
    }));
}

/// REQ-CLEAN-0008
#[test]
fn rejects_invalid_drop_contract() {
    let source = "struct Counter { value: Int, } perform Drop for Counter { verb drop(abs self: Counter) { } }";
    let error = analyze_source(source).expect_err("Drop must require an exclusive receiver");
    assert!(
        matches!(error.kind, SemanticErrorKind::RoleMethod(RoleMethodError::Mismatch { role, method }) if role == "Drop" && method == "drop")
    );
}

/// REQ-CLEAN-0034, REQ-OWN-0051, REQ-CLEAN-0057, REQ-CLEAN-0060
#[test]
fn records_explicit_drop_for_backend_lowering() {
    let source = "verb main() { erg buffer: Buffer = Buffer[4]; drop(buffer); }";
    let model = analyze_source(source).expect("explicit drop should be valid");
    let buffer_index = model
        .bindings
        .iter()
        .position(|binding| binding.name == "buffer")
        .expect("buffer binding should be registered");
    assert_eq!(model.explicit_drops.len(), 1);
    assert_eq!(model.explicit_drops[0].binding_index, buffer_index);
    assert!(model.cleanup_plans.iter().all(|plan| {
        plan.actions.iter().all(|action| {
            !matches!(action, CleanupAction::DropBinding { binding_index } if *binding_index == buffer_index)
        })
    }));
}

/// REQ-CLEAN-0014, REQ-OWN-0023
#[test]
fn rejects_drop_while_owner_is_frozen_or_exclusively_loaned() {
    let frozen = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { } } verb main() -> Int { erg counter = Counter { value: 7, }; { abs view = ref counter; drop(counter); } return 0; }";
    let error = analyze_source(frozen).expect_err("a frozen owner must not be dropped");
    assert!(matches!(error.kind, SemanticErrorKind::DropFrozen { name, .. } if name == "counter"));

    let loaned = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { } } verb use(ins counter: Counter) { drop(counter); }";
    let error = analyze_source(loaned).expect_err("an ins loan must not be dropped");
    assert!(matches!(error.kind, SemanticErrorKind::DropBorrow { name } if name == "counter"));
}

/// REQ-OWN-0006, REQ-CLEAN-0012, REQ-OWN-0051, REQ-OWN-0052, REQ-CLEAN-0060, REQ-CLEAN-0062
#[test]
fn moved_owner_is_removed_from_drop_plan() {
    let source = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { } } verb consume(dat value: Counter) { } verb main() -> Int { erg counter = Counter { value: 7, }; consume(value: dat counter); return 0; }";
    let model = analyze_source(source).expect("moved owner should be valid");
    let counter_index =
        model.bindings.iter().position(|binding| binding.name == "counter").unwrap();
    assert!(model.cleanup_plans.iter().all(|plan| {
        plan.actions.iter().all(|action| !matches!(action, CleanupAction::DropBinding { binding_index } if *binding_index == counter_index))
    }));
}

/// REQ-CLEAN-0008
#[test]
fn drop_receiver_uses_the_instrumental_role() {
    let source = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { } } verb main() -> Int { erg counter = Counter { value: 7, }; return 0; }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty());
    let program = parse(tokens).expect("source should parse");
    let method = match &program.declarations[1] {
        actus::ast::TopLevelDecl::Perform(perform) => &perform.methods[0],
        _ => panic!("expected Drop performance"),
    };
    assert_eq!(method.params[0].role, Role::Ins);
}

/// REQ-CLEAN-0015, REQ-CLEAN-0065
#[test]
fn try_error_path_plans_drop_cleanup() {
    let source = "struct Counter { value: Int, } perform Drop for Counter { verb drop(ins self: Counter) { } } verb fail() -> Result[Int, Int] { return Err(1); } verb worker() -> Result[Int, Int] { erg counter = Counter { value: 9, }; fail()?; return Ok(0); }";
    let model = analyze_source(source).expect("try path should be valid");
    assert!(model.return_unwind_plans.iter().any(|plan| {
        plan.scopes.iter().any(|scope| {
            scope.actions.iter().any(|action| matches!(action, CleanupAction::DropBinding { binding_index } if model.bindings[*binding_index].name == "counter"))
        })
    }));
}

#[test]
fn explains_that_a_moved_arena_cannot_be_dropped() {
    let source = "verb take(dat held: Arena[64]) -> Int { return 0; }\nverb main() -> Int {\n    erg arena = Arena[64]();\n    take(held: dat arena);\n    drop(arena);\n    return 0;\n}\n";
    let error = analyze_source(source).expect_err("a moved arena must not be dropped");
    assert!(matches!(&error.kind, SemanticErrorKind::UseAfterMove { name } if name == "arena"));
    let message = actus::diagnostics::render_semantic_error(source, &error);
    assert!(message.contains("use of moved binding"), "unexpected message: {message}");
}

/// REQ-CLEAN-0060
#[test]
fn keeps_the_double_drop_message_for_a_second_drop() {
    let source = "verb main() { erg buffer: Buffer = Buffer[4]; drop(buffer); drop(buffer); }\n";
    let error = analyze_source(source).expect_err("a dropped buffer must not be dropped again");
    let message = actus::diagnostics::render_semantic_error(source, &error);
    assert!(matches!(&error.kind, SemanticErrorKind::DoubleDrop { name } if name == "buffer"));
    assert!(message.contains("dropped twice"), "unexpected message: {message}");
}

/// REQ-CLEAN-0013, REQ-CLEAN-0019, REQ-CLEAN-0066
#[test]
fn drops_the_remaining_fields_of_a_partly_moved_owner_once() {
    let source = "struct Holder { erg held: Buffer, } verb take(dat buffer: Buffer) { drop(buffer); } verb main() { erg holder = Holder { held: Buffer[4], }; take(buffer: dat holder.held); drop(holder); }";
    analyze_source(source).expect("a partly moved owner is dropped for its remaining fields");
}

/// `T` has a drop contract that runs `BODY`; `sink` releases a `T` it receives, `make` returns a
/// new one, `churn` makes one and releases it, `Holder` owns one, and `U` has a drop contract
/// that makes a `T`.
const REENTRY: &str = "struct T { id: Int, } struct Holder { erg t: T, n: Int, } \
struct U { id: Int, } verb sink(dat t: T) { } verb make() -> T { return T { id: 4, }; } \
verb churn() { erg t: T = make(); } verb look(abs t: T) -> Int { return t.id; } \
verb mend(ins t: T) { t.id = 0; } \
perform Drop for T { verb drop(ins self: T) { BODY } } \
verb main() -> Int { erg t: T = T { id: 1, }; return 0; }";

fn reentry(body: &str) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    analyze_source(&REENTRY.replace("BODY", body))
}

/// A drop contract that creates or receives an owner of its own type, directly, inside a holder,
/// through a verb it calls or through the drop contract of a value it releases, runs itself
/// again when that owner ends, and is rejected.
///
/// REQ-CLEAN-0052, BUG-0208
#[test]
fn rejects_a_drop_contract_that_ends_an_owner_of_its_own_type() {
    let other_contract =
        "perform Drop for U { verb drop(ins self: U) { erg t: T = T { id: 9, }; } } ";
    for (label, body, extra) in [
        ("local", "erg other: T = T { id: 2, }; println(int: self.id);", ""),
        ("handed on", "sink(t: dat T { id: 3, });", ""),
        ("discarded result", "make();", ""),
        ("copy handed on", "erg copy_of: T = T { id: self.id, }; sink(t: dat copy_of);", ""),
        ("callee", "churn();", ""),
        ("holder", "erg h: Holder = Holder { t: T { id: 5, }, n: 1, };", ""),
        ("other contract", "erg u: U = U { id: self.id, };", other_contract),
    ] {
        let source = format!("{extra}{}", REENTRY.replace("BODY", body));
        let error = analyze_source(&source).expect_err(label);
        assert!(
            matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(..)),
            "{label}: {error:?}"
        );
    }
}

/// The message names the type and the place in the contract that creates or receives the
/// owner.
///
/// REQ-CLEAN-0052, BUG-0208
#[test]
fn names_the_type_and_the_place_that_starts_the_contract_again() {
    for (body, place) in [
        ("erg other: T = T { id: 2, };", "in `other`"),
        ("churn();", "through `churn`"),
        ("erg h: Holder = Holder { t: T { id: 5, }, n: 1, };", "inside `h`, a `Holder`"),
        ("make();", "in a value that no binding receives"),
    ] {
        let source = REENTRY.replace("BODY", body);
        let error = analyze_source(&source).expect_err(body);
        let message = actus::diagnostics::render_semantic_error(&source, &error);
        assert!(message.contains("error[E1157]"), "{message}");
        assert!(
            message.contains(&format!("the drop contract of `T` creates an owner of `T` {place};")),
            "{message}"
        );
    }
}

/// A verb that the contract reaches and that discards the `Ok` payload of a `?` of the contract's
/// own type releases that payload, so the contract runs itself again, as with `make();`. The
/// type is not named `T`, so the type parameter of `Result` cannot be taken for it.
///
/// REQ-CLEAN-0052, REQ-CLEAN-0083, BUG-0221
#[test]
fn rejects_a_drop_contract_that_reaches_a_discarded_try_payload_of_its_own_type() {
    let contract = "struct Node { id: Int, } \
verb fresh() -> Result[Node, Int] { return Ok(Node { id: 2, }); } \
verb helper() -> Result[Int, Int] { BODY return Ok(1); } \
perform Drop for Node { verb drop(ins self: Node) { erg r = helper(); drop(r); } } \
verb main() -> Int { erg n = Node { id: 1, }; return 0; }";
    let error = analyze_source(&contract.replace("BODY", "fresh()?;"))
        .expect_err("the payload is a `Node` that ends");
    assert!(matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(..)), "{error:?}");
    analyze_source(&contract.replace("BODY", "")).expect("a helper that ends no `Node` is valid");
}

/// A contract that reads `self`, lends it with `abs` and `ins`, and owns values of other types
/// ends no `T`, and is accepted.
///
/// REQ-CLEAN-0052, BUG-0208
#[test]
fn accepts_a_drop_contract_that_lends_self_and_owns_other_types() {
    reentry(
        "erg b: Buffer = Buffer[1]; erg u: U = U { id: self.id, }; \
println(int: look(t: abs self)); mend(t: ins self);",
    )
    .expect("a contract that releases no `T` is valid");
}

/// Handing `self` itself on with `dat` is the loan escaping its call, as before.
///
/// REQ-CLEAN-0052, BUG-0208
#[test]
fn handing_self_on_stays_an_escaping_loan() {
    let error = reentry("sink(t: dat self);").expect_err("self is a loan");
    assert!(
        matches!(&error.kind, SemanticErrorKind::EscapingLoan { name } if name == "self"),
        "{error:?}"
    );
}
