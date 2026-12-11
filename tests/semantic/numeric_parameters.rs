//! Only a number can be given for a type parameter with the bound `Numeric`, so what has its
//! type is a value and not a participant (REQ-COPY-0032); every other type parameter stays the
//! type of a participant (REQ-OWN-0091).

use actus::semantic::{ScalarViewTypeError, SemanticError, SemanticErrorKind, analyze};

const PARTS: &str = "struct Cell[T] { v: T, erg w: T, } enum Kind[T] { One(T), Empty, } \
    role Show { verb show(abs self: Self) -> Int; } \
    perform Show for Int { verb show(abs self: Int) -> Int { return self; } } \
    verb any[U](dat v: U) -> Int { return 1; } \
    verb number[U: Numeric](dat v: U) -> U { return v; } ";

/// The analysis of the generic verb `verb f[T: BOUND](...)` that `rest` goes on from `(`.
fn analyzed(bound: &str, rest: &str) -> Result<(), SemanticError> {
    let source = format!("{PARTS}verb f[T{bound}]{rest} verb main() -> Int {{ return 0; }}");
    analyze(&actus::parser::parse(actus::lexer::scan(&source).0).expect(&source)).map(|_| ())
}

/// A read of a `T` out of a place, and the code that says that it is a participant's.
const READS: [&str; 10] = [
    "(abs c: Cell[T]) -> T { return c.v; }",
    "(abs c: Cell[T]) -> T { erg x = c.w; return x; }",
    "(ins c: Cell[T]) -> T { return c.w; }",
    "(erg c: Cell[T]) -> T { return c.v; }",
    "(abs a: Array[T, 4], erg i: Int) -> T { return a[i]; }",
    "(abs v: T) -> T { return v; }",
    "(abs v: T) -> Cell[T] { return Cell[T] { v: v, w: v, }; }",
    "(abs k: Kind[T], erg d: T) -> T { return case abs k { Kind.One(v) => v, Kind.Empty => d, }; }",
    "(erg v: T) -> Int { return any(v: v); }",
    "(erg v: T) -> Cell[T] { erg first = v; erg again = v; return Cell[T] { v: first, w: again, }; }",
];

/// REQ-COPY-0032, REQ-OWN-0091
#[test]
fn a_value_of_a_numeric_parameter_is_read_like_a_scalar() {
    for read in READS {
        for bound in [": Numeric", ": Numeric + Show", ": Show + Numeric"] {
            let result = analyzed(bound, read);
            assert!(result.is_ok(), "{bound} {read}: {:?}", result.err().map(|error| error.kind));
        }
        for bound in ["", ": Show"] {
            assert!(analyzed(bound, read).is_err(), "{bound} {read} is accepted");
        }
    }
    let view = analyzed("", READS[0]).expect_err("a participant is not taken out of a view");
    assert!(matches!(view.kind, SemanticErrorKind::MoveOutOfView { .. }), "{view:?}");
}

/// REQ-COPY-0032, REQ-COPY-0029
#[test]
fn a_numeric_parameter_is_copied_lent_and_given_on_like_a_scalar() {
    for accepted in [
        "(abs v: T) -> T { return copy(value: v); }",
        "(abs v: T) -> T { return number(v: v); }",
        "(ins v: T, erg by: T) { v = by; }",
        "(abs k: Kind[T], erg d: T) -> T { return case abs k { Kind.One(v) => v, Kind.Empty => d, }; }",
        "(erg v: T) -> T { f(v: ins v, by: v); return v; }",
    ] {
        let verb = accepted.replace("{ f(v: ins v, by: v);", "{ lend(v: ins v, by: v);");
        let lend = " verb lend[L: Numeric](ins v: L, erg by: L) { v = by; }";
        let result = analyzed(": Numeric", &format!("{verb}{lend}"));
        assert!(result.is_ok(), "{accepted}: {:?}", result.err().map(|error| error.kind));
    }
    let unwritten = analyzed(
        ": Numeric",
        "(erg v: T) -> T { lend(v: v); return v; } verb lend[L: Numeric](ins v: L) { v = v; }",
    );
    assert!(
        matches!(
            unwritten.as_ref().map_err(|error| &error.kind),
            Err(SemanticErrorKind::InvalidArgumentRole { .. })
        ),
        "{unwritten:?}"
    );
}

/// A number has no view.
///
/// REQ-COPY-0032, REQ-VIEW-0016, REQ-VIEW-0015
#[test]
fn a_numeric_parameter_has_no_view() {
    let views = [
        "(abs v: T) -> Int { return 0; } verb g[T: Numeric](abs o: Option[abs T]) -> Int { return 0; }",
        "(abs v: T) -> Int { return 0; } enum Held[T: Numeric] { One(abs T), }",
        "(abs v: T) -> Int { return 0; } struct Seen[T] { abs o: Option[abs T], } verb g[U: Numeric](abs o: Seen[U]) -> Int { return 0; }",
    ];
    for view in views {
        let error = analyzed("", view).expect_err(view);
        assert!(
            matches!(
                error.kind,
                SemanticErrorKind::ScalarViewType(
                    ScalarViewTypeError::Argument { .. }
                        | ScalarViewTypeError::Instantiation { .. }
                )
            ),
            "{view}: {error:?}"
        );
    }
    let field =
        analyzed("", "(abs v: T) -> Int { return 0; } struct Seen[T: Numeric] { abs v: T, }");
    assert!(
        matches!(
            field.as_ref().map_err(|error| &error.kind),
            Err(SemanticErrorKind::ScalarViewField { .. })
        ),
        "{field:?}"
    );
    let returned = analyzed(": Numeric", "(abs v: T) -> abs T { return ref v; }");
    assert!(
        matches!(
            returned.as_ref().map_err(|error| &error.kind),
            Err(SemanticErrorKind::InvalidAbsReturnOrigin { .. })
        ),
        "{returned:?}"
    );
    let unbound = analyzed("", "(abs v: T) -> Int { return 0; } struct Seen[T] { abs v: T, }");
    assert!(unbound.is_ok(), "{unbound:?}");
}
