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
