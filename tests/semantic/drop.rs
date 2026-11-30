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
