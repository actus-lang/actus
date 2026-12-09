//! The check that a struct or an enum does not hold a value of its own type (E1044).

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, SemanticModel, analyze};

fn analyze_source(source: &str) -> Result<SemanticModel, SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse"))
}

/// Analyzes `source` and returns the type the E1044 message names and the offset the error
/// points at.
fn recursive_type(source: &str) -> (String, usize) {
    let error = analyze_source(source).expect_err(source);
    match error.kind {
        SemanticErrorKind::RecursiveType { name } => (name, error.span.start),
        other => panic!("{source}: expected E1044, found {other:?}"),
    }
}

/// A type spelled like a type parameter of a type it holds, such as the `T` and `E` of
/// `Result[T, E]`, does not hold itself: the parameter names no declaration.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn accepts_a_type_spelled_like_a_type_parameter_of_a_type_it_holds() {
    for source in [
        "struct T { erg r: Result[Int, Int], }",
        "struct E { erg r: Result[Int, Int], }",
        "enum E { V(Result[Int, Int]), W, }",
        "enum T { V(Result[Int, Int]), W, }",
        "enum E { V { r: Result[Int, Int], }, W, }",
        "struct T { erg o: Option[Int], }",
        "struct Box[S] { item: S, } struct S { erg b: Box[Int], }",
        "enum Choice[U] { One(U), Two, } struct U { erg c: Choice[Int], }",
        "struct Pair[K, V] { k: K, v: V, } enum V { Holds(Pair[Int, Int]), Empty, }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

/// A cycle of two types reports the same type, at that type's declaration, however the
/// compiler's tables happen to be ordered in one run.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn reports_the_same_type_of_a_cycle_on_every_run() {
    let source = "struct Start { erg a: A, } struct B { erg a: A, } struct A { erg b: B, }";
    let declaration = source.find("struct A").expect("A is declared");
    for run in 0..32 {
        assert_eq!(recursive_type(source), ("A".to_owned(), declaration), "run {run}");
    }
}

/// A temporary directory of modules, removed when the test ends.
struct ModuleFixture(std::path::PathBuf);

impl ModuleFixture {
    fn new(module: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir()
            .join(format!("actus-recursive-types-{}-{next}", std::process::id()));
        std::fs::create_dir_all(root.join("shapes")).expect("create module directory");
        std::fs::write(root.join("shapes/shapes.act"), "open body;").expect("write facade");
        std::fs::write(root.join("shapes/body.act"), module).expect("write module");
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

/// A type of another module is compared by its identity: a parameter of a generic type of a
/// module, or of `Result`, is not a type of the program that is spelled like it.
///
/// REQ-TYPE-0003, BUG-0232
#[test]
fn compares_types_of_other_modules_by_identity() {
    for (label, module, main) in [
        (
            "module T holds a Result",
            "open struct T { erg r: Result[Int, Int], }",
            "import shapes; struct U { erg t: shapes::T, }",
        ),
        (
            "module E holds a Result",
            "open enum E { V(Result[Int, Int]), W, }",
            "import shapes; struct U { erg e: shapes::E, }",
        ),
        (
            "program T holds a module generic",
            "open struct Wrap[T] { item: T, }",
            "import shapes; struct T { erg w: shapes::Wrap[Int], }",
        ),
        (
            "program S holds a module generic",
            "open struct Box[S] { item: S, }",
            "import shapes; struct S { erg b: shapes::Box[Int], }",
        ),
    ] {
        let fixture = ModuleFixture::new(module);
        if let Err(error) = fixture.analyze(main) {
            panic!("{label}: {error:?}");
        }
    }
}

/// A struct or an enum that holds itself in place through a type argument of `Option`,
/// `Result` or a generic type of the program, through a payload, or through another type,
/// has no finite layout. Each entry is the source, the type the message names and the start
/// of that type's declaration.
///
/// REQ-TYPE-0003, REQ-OWN-0028, BUG-0231
#[test]
fn rejects_a_type_that_holds_itself_through_a_type_argument() {
    for (source, name, declaration) in [
        ("struct S { erg o: Option[S], }", "S", "struct S"),
        ("struct S { o: Option[S], }", "S", "struct S"),
        ("struct S { erg r: Result[S, Int], }", "S", "struct S"),
        ("struct S { erg r: Result[Int, S], }", "S", "struct S"),
        ("struct S { erg o: Option[Option[S]], }", "S", "struct S"),
        ("struct S { erg r: Result[Option[S], Int], }", "S", "struct S"),
        ("struct Box[T] { item: T, } struct S { erg b: Box[S], }", "S", "struct S"),
        ("enum Maybe[T] { Just(T), Nothing, } struct S { erg m: Maybe[S], }", "S", "struct S"),
        ("struct Wrap[T] { item: Option[T], } struct S { erg w: Wrap[S], }", "S", "struct S"),
        ("struct Box[T] { item: T, } struct W[T] { erg b: Box[W[T]], }", "W", "struct W"),
        ("struct A { erg b: Option[B], } struct B { erg a: A, }", "A", "struct A"),
        (
            "struct A { erg b: Option[B], } struct B { erg c: Option[C], } struct C { erg a: Option[A], }",
            "A",
            "struct A",
        ),
        ("enum L { Cons(Option[L]), Nil, }", "L", "enum L"),
        ("enum L { Cons { next: Option[L], }, Nil, }", "L", "enum L"),
        ("enum L { Cons(Result[L, Int]), Nil, }", "L", "enum L"),
        ("struct Pair[K, V] { k: K, v: V, } enum L { Cons(Pair[Int, L]), Nil, }", "L", "enum L"),
        ("struct W { o: Option[S], } struct S { abs w: W, }", "S", "struct S"),
    ] {
        let start = source.find(declaration).expect("the declaration is in the source");
        assert_eq!(recursive_type(source), (name.to_owned(), start), "{source}");
    }
}

/// A view takes no part in the layout: `Option[abs S]` holds the address of an `S` that
/// something else owns, an `abs` field holds an address, and a generic type that mentions its
/// parameter only through a view does not hold the argument.
///
/// REQ-TYPE-0003, BUG-0231
#[test]
fn accepts_a_type_that_holds_itself_only_through_a_view() {
    for source in [
        "struct S { erg o: Option[abs S], }",
        "struct S { o: Option[ins S], }",
        "struct S { abs o: Option[S], }",
        "struct S { abs o: Option[abs S], }",
        "enum L { Next(Option[abs L]), Nil, }",
        "enum Tree { Leaf(Int), Node { left: Option[abs Tree], right: Option[abs Tree], }, }",
        "struct Box[T] { item: T, } struct S { erg o: Option[Box[abs S]], }",
        "struct Box[T] { item: T, } struct S { abs b: Box[S], }",
        "struct Holder[T] { abs v: T, } struct S { h: Holder[S], }",
        "struct Wrap[T] { item: Option[abs T], } struct S { erg w: Wrap[S], }",
        "struct Pair[K, V] { k: K, v: V, } enum L { Cons(Pair[Int, Option[abs L]]), Nil, }",
        "struct Box[T] { item: T, } struct S { erg b: Box[Box[Int]], }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

/// A cycle through `Option` names the same type on every run.
///
/// REQ-TYPE-0003, BUG-0231, BUG-0232
#[test]
fn reports_the_same_type_of_a_cycle_through_option_on_every_run() {
    let source = "struct B { erg a: Option[A], } struct A { erg b: Option[B], }";
    let declaration = source.find("struct A").expect("A is declared");
    for run in 0..32 {
        assert_eq!(recursive_type(source), ("A".to_owned(), declaration), "run {run}");
    }
}

/// A type that holds itself through a generic type of another module is rejected, in the
/// program or in the module; a type that holds another module's type of the same spelling,
/// or holds itself only through a view, is accepted.
///
/// REQ-TYPE-0003, BUG-0231, BUG-0232
#[test]
fn walks_type_arguments_across_modules() {
    for (label, module, main, rejected) in [
        (
            "program S in a module generic",
            "open struct Wrap[T] { item: T, }",
            "import shapes; struct S { erg w: shapes::Wrap[S], }",
            Some("S"),
        ),
        (
            "module Node through Option",
            "open struct Node { erg next: Option[Node], }",
            "import shapes; struct U { id: Int, }",
            Some("Node"),
        ),
        (
            "program S in a module generic behind a view",
            "open struct Wrap[T] { item: Option[abs T], }",
            "import shapes; struct S { erg w: shapes::Wrap[S], }",
            None,
        ),
        (
            "program T holds an Option of the module's T",
            "open struct T { id: Int, }",
            "import shapes; struct T { erg r: Option[shapes::T], }",
            None,
        ),
    ] {
        let fixture = ModuleFixture::new(module);
        match (fixture.analyze(main), rejected) {
            (Ok(()), None) => {}
            (Err(actus::modules::ModuleError::Semantic(error)), Some(expected)) => assert!(
                matches!(&error.kind, SemanticErrorKind::RecursiveType { name } if name == expected),
                "{label}: {error:?}"
            ),
            (result, _) => panic!("{label}: {result:?}"),
        }
    }
}

/// A fixed array holds its elements in place, so a struct or an enum that holds an array of
/// itself, directly or through `Option`, `Result`, a generic type or another type, has no
/// finite layout. Each entry is the source, the type the message names and the start of that
/// type's declaration.
///
/// REQ-TYPE-0003
#[test]
fn rejects_a_type_that_holds_itself_through_an_array() {
    let buf = "struct Buf[T, N: Usize] { items: Array[T, N], }";
    for (source, name, declaration) in [
        ("struct S { erg a: Array[S, 2], }".to_owned(), "S", "struct S"),
        ("struct S { a: Array[S, 2], }".to_owned(), "S", "struct S"),
        ("struct S { erg a: Array[Option[S], 2], }".to_owned(), "S", "struct S"),
        ("struct S { erg a: Array[Array[S, 2], 2], }".to_owned(), "S", "struct S"),
        ("enum L { Many(Array[L, 3]), Nil, }".to_owned(), "L", "enum L"),
        ("enum L { Many { items: Array[L, 3], }, Nil, }".to_owned(), "L", "enum L"),
        (format!("{buf} struct S {{ erg b: Buf[S, 2], }}"), "S", "struct S"),
        (
            "struct Buf[T] { items: Array[T, 4], } struct S { erg b: Buf[S], }".to_owned(),
            "S",
            "struct S",
        ),
        ("struct S { erg o: Option[Array[S, 2]], }".to_owned(), "S", "struct S"),
        ("struct S { erg r: Result[Array[S, 2], Int], }".to_owned(), "S", "struct S"),
        (
            "struct Box[T] { item: T, } struct S { erg b: Box[Array[S, 2]], }".to_owned(),
            "S",
            "struct S",
        ),
        ("struct A { erg b: Array[B, 2], } struct B { erg a: A, }".to_owned(), "A", "struct A"),
    ] {
        let start = source.find(declaration).expect("the declaration is in the source");
        assert_eq!(recursive_type(&source), (name.to_owned(), start), "{source}");
    }
}

/// An array of views holds addresses, an `abs` field of an array type holds an address, and an
/// array of a type that does not hold the declaration holds no value of it.
///
/// REQ-TYPE-0003
#[test]
fn accepts_an_array_that_holds_no_value_of_the_type() {
    for source in [
        "struct S { erg a: Array[abs S, 2], }",
        "struct S { a: Array[Option[abs S], 2], }",
        "struct S { erg b: Option[Array[abs S, 2]], }",
        "struct S { abs a: Array[S, 2], }",
        "struct Item { id: Int, } struct S { erg a: Array[Item, 4], }",
        "struct Buf[T, N: Usize] { items: Array[T, N], } struct S { erg b: Buf[Int, 2], }",
        "struct Holder[T, N: Usize] { abs items: Array[T, N], } struct S { erg h: Holder[S, 2], }",
        "struct Buf[T] { items: Array[T, 4], } struct S { erg b: Buf[Option[abs S]], }",
    ] {
        analyze_source(source).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

/// An `abs` field or an `abs` payload that names a declaration closes a cycle through it, as it
/// did before type arguments were walked: the view's own type is the edge, and only its type
/// arguments are behind the address. So `W` holding an `Option[S]` and `S` viewing a `W` is a
/// cycle, while `S` viewing an `Option[S]` is not.
///
/// REQ-TYPE-0003, BUG-0231
#[test]
fn keeps_rejecting_a_cycle_that_a_view_field_closes() {
    for (source, name, declaration) in [
        ("struct W { o: Option[S], } struct S { abs w: W, }", "S", "struct S"),
        ("struct W { s: S, } struct S { abs w: W, }", "S", "struct S"),
        ("struct S { abs o: S, }", "S", "struct S"),
        ("enum L { Next(abs L), Nil, }", "L", "enum L"),
    ] {
        let start = source.find(declaration).expect("the declaration is in the source");
        assert_eq!(recursive_type(source), (name.to_owned(), start), "{source}");
    }
}
