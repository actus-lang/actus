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

/// A program type `NAME` with a drop contract that runs `BODY`; `EXTRA` declares what the body
/// needs.
const NAMED_CONTRACT: &str = "EXTRA struct NAME { id: Int, } \
perform Drop for NAME { verb drop(ins self: NAME) { BODY } } \
verb main() -> Int { erg owner = NAME { id: 1, }; return 0; }";

fn named_contract(
    name: &str,
    body: &str,
    extra: &str,
) -> Result<actus::semantic::SemanticModel, actus::semantic::SemanticError> {
    let source = NAMED_CONTRACT.replace("EXTRA", extra).replace("BODY", body);
    analyze_source(&source.replace("NAME", name))
}

const HELPER: &str = "verb helper() -> Result[Int, Int] { return Ok(1); }";
const PAIR: &str = "struct Pair[K, V] { k: K, v: V, }";
const BOX: &str = "struct Box[U] { item: U, }";
const CHOICE: &str = "enum Choice[U] { One(U), Two, }";

/// A type parameter of `Result`, `Option` or a generic type of the program names no
/// declaration: a value whose type arguments hold no owner of the contract's type ends none,
/// even when the contract's type is spelled like the parameter, so the contract is accepted.
///
/// REQ-CLEAN-0052, BUG-0223
#[test]
fn accepts_a_drop_contract_of_a_type_spelled_like_a_type_parameter() {
    for (name, body, extra) in [
        ("T", "erg r = helper(); drop(r);", HELPER),
        ("E", "erg r = helper(); drop(r);", HELPER),
        ("T", "erg o: Option[Int] = Option[Int].Some(3); drop(o);", ""),
        ("T", "erg r: Result[Option[Int], Int] = Ok(Option[Int].Some(1)); drop(r);", ""),
        ("K", "erg p = Pair[Int, Int] { k: 1, v: 2, }; drop(p);", PAIR),
        ("V", "erg p = Pair[Int, Int] { k: 1, v: 2, }; drop(p);", PAIR),
        ("U", "erg b = Box[Int] { item: 3, }; drop(b);", BOX),
        ("U", "erg c: Choice[Int] = Choice[Int].One(3); drop(c);", CHOICE),
    ] {
        named_contract(name, body, extra)
            .unwrap_or_else(|error| panic!("{name}: {body}: {error:?}"));
    }
}

/// A value whose type arguments hold an owner of the contract's type ends one, whatever the
/// type is called, so the contract still runs itself again and is rejected.
///
/// REQ-CLEAN-0052, BUG-0223
#[test]
fn rejects_a_drop_contract_that_ends_its_own_type_through_a_type_argument() {
    for (name, body, extra) in [
        ("T", "erg r: Result[NAME, Int] = Ok(NAME { id: 2, }); drop(r);", ""),
        ("E", "erg r: Result[Int, NAME] = Err(NAME { id: 2, }); drop(r);", ""),
        ("T", "erg o: Option[NAME] = Option[NAME].Some(NAME { id: 2, }); drop(o);", ""),
        (
            "T",
            "erg r: Result[Option[NAME], Int] = Ok(Option[NAME].Some(NAME { id: 2, })); drop(r);",
            "",
        ),
        ("K", "erg p = Pair[Int, NAME] { k: 1, v: NAME { id: 2, }, }; drop(p);", PAIR),
        ("U", "erg b = Box[NAME] { item: NAME { id: 2, }, }; drop(b);", BOX),
        ("U", "erg c: Choice[NAME] = Choice[NAME].One(NAME { id: 2, }); drop(c);", CHOICE),
        ("Node", "erg b = Box[NAME] { item: NAME { id: 2, }, }; drop(b);", BOX),
    ] {
        let error = named_contract(name, body, extra).expect_err(body);
        assert!(
            matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(target, _) if target == name),
            "{name}: {body}: {error:?}"
        );
    }
}

/// A temporary directory of modules, removed when the test ends.
struct ModuleFixture(std::path::PathBuf);

impl ModuleFixture {
    fn new(files: &[(&str, &str)]) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("actus-drop-reentry-{}-{next}", std::process::id()));
        for (relative, source) in files {
            let path = root.join(relative);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
            std::fs::write(path, source).expect("write module");
        }
        Self(root)
    }

    fn analyze(&self, main: &str) -> Result<(), actus::modules::ModuleError> {
        let (tokens, errors) = scan(main);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let program = parse(tokens).expect("source should parse");
        actus::modules::analyze_with_imports(
            &program,
            &actus::modules::ModuleResolver::new(&self.0),
        )
        .map(|_| ())
    }
}

impl Drop for ModuleFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A module `shapes` that declares its own `T`; `CONTRACT` is put in the module.
const SHAPES_T: &str = "open struct T { id: Int, } \
open verb make() -> T { return T { id: 1, }; } CONTRACT";

/// A `T` of another module is another declaration: a contract of the program's own `T` that
/// ends one, or a contract of the module's `T` that ends a `Result[Int, Int]`, is accepted; a
/// contract that ends its own `T` through a type argument is rejected, in either module.
///
/// REQ-CLEAN-0052, BUG-0223
#[test]
fn compares_the_contract_type_by_identity_across_modules() {
    let helper_contract = format!(
        "{HELPER} perform Drop for T {{ verb drop(ins self: T) {{ erg r = helper(); drop(r); }} }}"
    );
    let own_contract = "perform Drop for T { verb drop(ins self: T) { \
erg r: Result[T, Int] = Ok(T { id: 2, }); drop(r); } }";
    let uses_shapes = "import shapes; verb main() -> Int { erg t: shapes::T = shapes::make(); \
return 0; }";
    let local_t = "import shapes; struct T { id: Int, } CONTRACT verb main() -> Int { \
erg u = T { id: 2, }; erg t: shapes::T = shapes::make(); return 0; }";
    let other_t = "perform Drop for T { verb drop(ins self: T) { \
erg other: shapes::T = shapes::make(); } }";
    for (label, module_contract, main, accepted) in [
        (
            "module contract, Result[Int, Int]",
            helper_contract.as_str(),
            uses_shapes.to_owned(),
            true,
        ),
        ("main contract ends shapes::T", "", local_t.replace("CONTRACT", other_t), true),
        ("module contract ends its own T", own_contract, uses_shapes.to_owned(), false),
        ("main contract ends its own T", "", local_t.replace("CONTRACT", own_contract), false),
    ] {
        let fixture = ModuleFixture::new(&[
            ("shapes/shapes.act", "open body;"),
            ("shapes/body.act", &SHAPES_T.replace("CONTRACT", module_contract)),
        ]);
        match (fixture.analyze(&main), accepted) {
            (Ok(()), true) => {}
            (Err(actus::modules::ModuleError::Semantic(error)), false) => assert!(
                matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(..)),
                "{label}: {error:?}"
            ),
            (result, _) => panic!("{label}: {result:?}"),
        }
    }
}

/// `Node` has a drop contract that runs `BODY`. `consume` releases the `T` it receives, `pass`
/// hands it on to `consume`, `boxed` puts it in a `Box[T]` that it releases, `spawn` makes and releases a `Node` whatever its `T`, `again`
/// hands a new `Node` to `consume`, and `look` and `mend` borrow their `T`.
const GENERIC_REENTRY: &str = "struct Node { id: Int, } struct Tag { n: Int, } \
struct Box[U] { item: U, } verb consume[T](dat x: T) { } \
verb pass[T](dat x: T) { consume[T](x: dat x); } \
verb boxed[T](dat x: T) { erg b = Box[T] { item: x, }; } \
verb spawn[T](abs x: T) { erg n = Node { id: 3, }; } \
verb again(abs id: Int) { consume[Node](x: dat Node { id: id, }); } \
verb look[T](abs x: T) { } verb mend[T](ins x: T) { } \
perform Drop for Node { verb drop(ins self: Node) { BODY } } \
verb main() -> Int { erg n = Node { id: 1, }; return 0; }";

/// A drop contract that hands an owner of its own type to a generic verb, directly or through a
/// verb it calls, with the type argument written or inferred, runs itself again when the generic
/// verb releases it: the walk enters the generic verb with the type arguments of the call.
///
/// REQ-CLEAN-0052, BUG-0229
#[test]
fn rejects_a_drop_contract_that_hands_its_own_type_to_a_generic_verb() {
    for (body, callee) in [
        ("consume[Node](x: dat Node { id: 2, });", "consume"),
        ("consume(x: dat Node { id: 2, });", "consume"),
        ("again(id: abs self.id);", "again"),
        ("pass[Node](x: dat Node { id: 2, });", "pass"),
        ("boxed[Node](x: dat Node { id: 2, });", "boxed"),
        ("consume[Box[Node]](x: dat Box[Node] { item: Node { id: 2, }, });", "consume"),
        ("spawn[Int](x: abs 1);", "spawn"),
    ] {
        let source = GENERIC_REENTRY.replace("BODY", body);
        let error = analyze_source(&source).expect_err(body);
        let message = actus::diagnostics::render_semantic_error(&source, &error);
        assert!(message.contains("error[E1157]"), "{body}: {message}");
        assert!(
            message.contains(&format!(
                "the drop contract of `Node` creates an owner of `Node` through `{callee}`; \
that owner's release runs the same drop contract again, so the cleanup never ends"
            )),
            "{body}: {message}"
        );
    }
}

/// A generic verb ends the `T` it is handed when a branch does not name it, or when it is inside
/// a value that no binding receives, so a drop contract that hands it an owner of its own type
/// runs itself again. The check is made with the verb as it is declared, where `T` may be a
/// resource.
///
/// REQ-CLEAN-0052, BUG-0229
#[test]
fn rejects_a_drop_contract_whose_owner_a_generic_verb_does_not_name() {
    let verbs = "verb skip[T](dat x: Option[T]) { case dat x { _ => { }, }; } \
verb part[T](dat x: Option[T]) -> Int { return case dat x { Option.Some(_) => 1, Option.None => 0, }; } \
struct Kept[U] { item: U, n: Int, } \
verb keep[T](dat x: T) -> Kept[T] { return Kept[T] { item: x, n: 1, }; } \
verb read[T](dat x: T) -> Int { return keep(x: dat x).n; }";
    for (body, callee) in [
        ("skip[Node](x: dat Option[Node].Some(Node { id: 2, }));", "skip"),
        ("println(int: part[Node](x: dat Option[Node].Some(Node { id: 2, })));", "part"),
        ("println(int: read[Node](x: dat Node { id: 2, }));", "read"),
    ] {
        let source = format!("{verbs} {}", GENERIC_REENTRY.replace("BODY", body));
        let error = analyze_source(&source).expect_err(body);
        let message = actus::diagnostics::render_semantic_error(&source, &error);
        assert!(message.contains(&format!("of `Node` through `{callee}`")), "{body}: {message}");
    }
}

/// Lending `self` to a generic verb with `abs` or `ins`, and handing a generic verb an owner of
/// another type, releases no `Node`, so the contract is accepted.
///
/// REQ-CLEAN-0052, BUG-0229
#[test]
fn accepts_a_drop_contract_that_lends_self_to_a_generic_verb() {
    for body in [
        "look[Node](x: abs self); mend[Node](x: ins self);",
        "look(x: abs self); mend(x: ins self);",
        "consume[Tag](x: dat Tag { n: self.id, }); pass[Tag](x: dat Tag { n: 1, });",
        "boxed[Tag](x: dat Tag { n: 2, }); consume[Box[Tag]](x: dat Box[Tag] { item: Tag { n: 3, }, });",
    ] {
        analyze_source(&GENERIC_REENTRY.replace("BODY", body))
            .unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}

/// A contract that gives its whole `self` a new value ends the value that `self` held, which
/// starts the contract again, also when a verb it lends `self` to, generic or not, does so. A new value for a
/// field ends only what the field held.
///
/// BUG-0274, REQ-CLEAN-0089, REQ-CLEAN-0052
#[test]
fn rejects_a_drop_contract_that_replaces_the_whole_of_self() {
    for body in [
        "self = T { id: 2, };",
        "renew(t: ins self);",
        "renewed(t: ins self, v: dat T { id: 3, });",
    ] {
        let source = format!(
            "{} verb renew(ins t: T) {{ t = T {{ id: 3, }}; }} \
verb renewed[X](ins t: X, dat v: X) {{ t = v; }}",
            REENTRY.replace("BODY", body)
        );
        let error = analyze_source(&source).expect_err(body);
        assert!(
            matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(..)),
            "{body}: {error:?}"
        );
    }
    reentry("self.id = 2;").expect("a field of `self` may be given a new value");
}

/// The release of a value ends what the value holds, and nothing else that its type names: not a
/// type argument that no field has the type of, and not what a view in it observes.
///
/// REQ-CLEAN-0092
#[test]
fn a_value_that_only_names_the_type_of_the_contract_does_not_end_one() {
    let types = "struct Handle[U] { erg slot: Buffer, } struct Own[U] { erg item: U, } \
struct Holder { erg node: Node, } enum Found { At(abs Holder), Made(Buffer), } ";
    for (body, ends) in [
        ("erg h = Handle[Node] { slot: Buffer[1], };", false),
        ("erg f = Found.Made(Buffer[2]);", false),
        ("erg h = Handle[Own[Node]] { slot: Buffer[1], };", false),
        ("erg o = Own[Node] { item: Node { id: 1, }, };", true),
        ("erg o = Option[Own[Node]].None; drop(o);", true),
    ] {
        let source = format!("{types}{}", GENERIC_REENTRY.replace("BODY", body));
        match analyze_source(&source) {
            Ok(_) => assert!(!ends, "{body}"),
            Err(error) => {
                assert!(ends, "{body}: {error:?}");
                assert!(
                    matches!(error.kind, SemanticErrorKind::ReenteredDropContract(..)),
                    "{error:?}"
                );
            }
        }
    }
}

/// A generic verb that calls a method of its type parameter calls the one of the type it is
/// given, and an owner may go round the type parameters of a verb that calls itself any number of
/// times.
///
/// REQ-CLEAN-0052, REQ-CLEAN-0086
#[test]
fn a_generic_verb_is_followed_with_the_types_it_is_given() {
    let verbs = "role Run { verb run(abs self: Self) -> Int; } \
perform Run for Tag { verb run(abs self: Tag) -> Int { return self.n; } } \
perform Run for Node { verb run(abs self: Node) -> Int { erg z = Node { id: 2, }; return z.id; } } \
verb go[T: Run](abs x: T) -> Int { return run(self: abs x); } verb end[A](abs n: Int) {} \
struct X { n: Int, } struct Y { n: Int, } verb made[T]() { erg o = Option[T].None; drop(o); } \
verb turn[A, B, C](abs n: Int) { if n > 0 { turn[B, C, A](n: abs n - 1); } else { made[A](); } } ";
    for (body, ends) in [
        ("erg tag = Tag { n: 7, }; println(int: go(x: abs tag));", false),
        ("println(int: go(x: abs self));", true),
        ("turn[X, Y, Tag](n: abs 2);", false),
        ("turn[X, Y, Node](n: abs 2);", true),
        ("turn[X, Node, Y](n: abs 2);", true),
    ] {
        let source = format!("{verbs}{}", GENERIC_REENTRY.replace("BODY", body));
        assert_eq!(analyze_source(&source).is_err(), ends, "{body}");
    }
}

/// Every call that a contract can make is followed, wherever in a statement it stands.
///
/// REQ-CLEAN-0052
#[test]
fn rejects_a_drop_contract_that_reaches_a_call_anywhere_in_a_statement() {
    let verbs = "verb churn() -> Int { erg n = Node { id: 2, }; return n.id; } ";
    for body in [
        "if self.id == 1 {} else if self.id == 2 { churn(); }",
        "if self.id == 1 {} else if churn() == 2 {}",
        "case self.id { 1 if churn() == 2 => {}, _ => {}, };",
        "erg b = Buffer[churn()];",
        "erg xs = Array[Int, 3](); xs[churn() as u32] = 1;",
    ] {
        let source = format!("{verbs}{}", GENERIC_REENTRY.replace("BODY", body));
        let error = analyze_source(&source).expect_err(body);
        assert!(matches!(&error.kind, SemanticErrorKind::ReenteredDropContract(..)), "{error:?}");
    }
}

/// REQ-CLEAN-0094, REQ-STD-0025
#[test]
fn a_type_of_the_language_has_no_drop_contract() {
    let contract = |target: &str| {
        format!(
            "struct Node {{ n: Int, }} struct Line {{ erg bytes: Buffer, }} enum Kind {{ One, Two, }} \
             perform Drop for {target} {{ verb drop(ins self: {target}) {{ }} }} verb main() {{ }}"
        )
    };
    for target in [
        "Buffer",
        "Int",
        "Bool",
        "u8",
        "f64",
        "Usize",
        "Array[Int, 2]",
        "Array[Node, 2]",
        "Option[Node]",
        "Result[Node, Int]",
        "Arena[64]",
        "Boxed[Node]",
    ] {
        let error = analyze_source(&contract(target)).expect_err(target);
        let code = actus::diagnostics::semantic_diagnostic(&error).code().to_string();
        assert_eq!(code, "E1169", "{target}: {error:?}");
    }
    for target in ["Node", "Line", "Kind"] {
        analyze_source(&contract(target)).expect(target);
    }
}

/// A type of the language is that type by whichever of its names a program
/// writes it, so no such name takes a drop contract. `SerializationError`,
/// `Map`, `Region[T]` and a volatile address, with its target or without one,
/// were unknown names where a program wrote them, and a contract for one of
/// them was accepted.
///
/// REQ-CLEAN-0094, REQ-CG-0049
#[test]
fn a_type_of_the_language_has_no_drop_contract_by_any_of_its_names() {
    let contract = |target: &str| {
        format!(
            "meta repr(C) meta volatile struct Registers {{ status: u32, }} \
             perform Drop for {target} {{ verb drop(ins self: {target}) {{ }} }} verb main() {{ }}"
        )
    };
    let targets = [
        "SerializationError",
        "Map",
        "Region[u8]",
        "VolatileWriteAddress",
        "VolatileWriteAddress[Registers]",
        "VolatileAddress[Registers]",
        "Void",
        "u7",
    ];
    let code = |target: &&str| match analyze_source(&contract(target)) {
        Ok(_) => "accepted".to_owned(),
        Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_string(),
    };
    let other: Vec<_> = targets.iter().filter(|target| code(target) != "E1169").collect();
    assert!(other.is_empty(), "a contract that is not E1169: {other:?}");
}
