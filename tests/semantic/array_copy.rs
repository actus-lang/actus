//! An `Array` of copy types is a copy type (ADR-0124, E1146), so the written
//! `copy(value: abs xs)` accepts it; an array of non-copy elements keeps E1021.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{ArrayCopyError, SemanticErrorKind, analyze};

const PRELUDE: &str = "meta copy struct Stamp { tick: u32, } meta copy enum Level { Low, High, } \
struct Plain { value: Int, } enum Mode { Idle, Busy, } ";

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let source = format!("{PRELUDE}verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
}

/// REQ-COPY-0024, REQ-COPY-0025
#[test]
fn accepts_a_copy_of_an_array_of_copy_types() {
    for element in ["Int", "u8", "Bool", "Stamp", "Level", "Array[u8, 2]", "Array[Stamp, 2]"] {
        let body = format!(
            "erg xs: Array[{element}, 2] = Array[{element}, 2](); \
             erg ys: Array[{element}, 2] = copy(value: abs xs);"
        );
        analyze_main(&body).unwrap_or_else(|error| panic!("{element}: {error:?}"));
    }
}

#[test]
fn keeps_the_original_array_readable_after_its_copy() {
    analyze_main(
        "erg xs: Array[Int, 2] = Array[Int, 2](); erg ys: Array[Int, 2] = copy(value: abs xs); \
         xs[0] = 1; ys[1] = 2;",
    )
    .expect("the copy and the original are independent owners");
}

/// An array moves like every aggregate where it is stored or given away, whatever its elements
/// are: what stores it owns it, and the binding that held it does not.
///
/// REQ-OWN-0035
#[test]
fn an_array_of_scalars_moves_where_it_is_stored_or_given_away() {
    let parts = "struct Row { erg cells: Array[u8, 4], } enum Page { Full { cells: Array[u8, 4], }, Empty, } \
        verb keep(erg cells: Array[u8, 4]) { } verb take(dat cells: Array[u8, 4]) { } \
        verb main() { erg row = Row { cells: Array[u8, 4](), }; \
        erg rows = Array[Array[u8, 4], 2](); erg cells = Array[u8, 4]();";
    let uses = [
        "erg o = Option[Array[u8, 4]].Some(cells); drop(o);",
        "erg p = Page.Full(cells: cells);",
        "rows[0] = cells;",
        "row.cells = cells;",
        "erg other = cells;",
        "row = Row { cells: cells, };",
        "keep(cells: erg cells);",
        "take(cells: dat cells);",
    ];
    let analyzed = |body: &str| {
        let (tokens, errors) = scan(&format!("{parts} {body} }}"));
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        analyze(&parse(tokens).expect("source should parse")).map_err(|error| error.kind)
    };
    for stored in uses {
        analyzed(stored).unwrap_or_else(|error| panic!("{stored}: {error:?}"));
        let error = analyzed(&format!("{stored} erg first = cells[0];")).expect_err(stored);
        let expected = ArrayCopyError::UseAfterMove {
            name: "cells".to_owned(),
            element: None,
            in_turn_before: false,
        };
        assert_eq!(error, SemanticErrorKind::ArrayCopy(Box::new(expected)), "{stored}");
        analyzed(
            &stored
                .replace("erg cells)", "copy(value: abs cells))")
                .replace("dat cells)", "dat copy(value: abs cells))"),
        )
        .unwrap_or_else(|error| panic!("{stored}: {error:?}"));
    }
}

/// REQ-COPY-0004, REQ-COPY-0025
#[test]
fn rejects_a_copy_of_an_array_of_non_copy_types() {
    for element in ["Buffer", "Plain", "Mode", "Array[Plain, 2]"] {
        let body = format!(
            "erg xs: Array[{element}, 2] = Array[{element}, 2](); \
             erg ys: Array[{element}, 2] = copy(value: abs xs);"
        );
        let error = analyze_main(&body).expect_err(element);
        let element = element.to_owned();
        let expected = ArrayCopyError::Elements { element: element.replace(", ", ",") };
        assert_eq!(error, SemanticErrorKind::ArrayCopy(Box::new(expected)), "{element}");
    }
}

/// The message of a use of an array after it moved says how it is stored twice.
///
/// REQ-OWN-0035, REQ-COPY-0025
#[test]
fn the_message_of_a_moved_array_says_what_to_write() {
    let message = |body: &str| {
        let source = format!("{PRELUDE}verb main() {{ {body} }}");
        let program = parse(scan(&source).0).expect("source should parse");
        let error = analyze(&program).expect_err(body);
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        format!("{} {}", diagnostic.code(), diagnostic.message())
    };
    for (body, expected) in [
        (
            "erg xs = Array[Int, 2](); erg o = xs; xs[0] = 1;",
            "E1005 use of moved binding `xs`: an array moves where it is stored or given away; \
             store a copy with `copy(value: abs xs)`",
        ),
        (
            "erg grid = Array[Array[Int, 3], 2](); erg row = Array[Int, 3](); for erg y in 0..2 { row[0] = y; grid[y] = row; }",
            "E1005 use of binding `row` moved in a previous loop iteration: an array moves where \
             it is stored or given away; store a copy with `copy(value: abs row)`, or declare the \
             array inside the loop",
        ),
        (
            "erg xs = Array[Array[Plain, 2], 2](); erg o = xs; xs[0] = Array[Plain, 2]();",
            "E1005 use of moved binding `xs`: an array moves where it is stored or given away; \
             store a copy with `copy(value: abs xs)` once `Plain` is declared `meta copy`",
        ),
        (
            "erg xs = Array[Buffer, 2](); erg o = xs; xs[0] = Buffer[1];",
            "E1005 use of moved binding `xs`",
        ),
        (
            "erg xs = Array[Plain, 2](); erg o = copy(value: abs xs);",
            "E1021 invalid `value` argument in intrinsic `copy`: the elements of the array, of \
             the type `Plain`, cannot be copied",
        ),
    ] {
        assert_eq!(message(body), expected, "{body}");
    }
}

#[test]
fn still_requires_an_abs_readable_array_operand() {
    let error = analyze_main(
        "erg xs: Array[Int, 2] = Array[Int, 2](); erg ys: Array[Int, 2] = copy(value: xs);",
    )
    .expect_err("the operand must be passed as abs");
    assert!(matches!(error, SemanticErrorKind::InvalidArgumentRole { .. }));
}
