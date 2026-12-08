//! An `abs` struct field is a read-only view of its source (ADR-0046 2.3). The
//! source is frozen for as long as the holder lives, which is the end of the
//! block that builds it, exactly as for an `abs` binding (ADR-0016). It cannot
//! be moved, dropped, or mutated while the view exists.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticErrorKind, analyze};

const PRELUDE: &str = "struct Plain { number: Int, } struct ViewBuffer { abs held: Buffer, } \
struct ViewPlain { abs held: Plain, } struct OwnPlain { erg inner: Plain, } \
struct Outer { erg view: ViewBuffer, } \
verb consume(dat held: Buffer) {} ";

fn analyze_main(body: &str) -> Result<actus::semantic::SemanticModel, SemanticErrorKind> {
    let source = format!("{PRELUDE}verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = parse(tokens).expect("source should parse");
    analyze(&program).map_err(|error| error.kind)
}

const BUFFER: &str = "erg source: Buffer = Buffer[4]; ";
const PLAIN: &str = "erg plain = Plain { number: 1, }; ";

/// REQ-VIEW-0011
#[test]
fn an_abs_field_freezes_its_source_while_the_holder_lives() {
    for (label, declare, build, action, expected) in [
        ("drop", BUFFER, "ViewBuffer { held: source, }", "drop(source);", "DropFrozen"),
        (
            "drop explicit ref",
            BUFFER,
            "ViewBuffer { held: ref source, }",
            "drop(source);",
            "DropFrozen",
        ),
        (
            "move to a binding",
            BUFFER,
            "ViewBuffer { held: source, }",
            "erg other = source;",
            "MoveFrozen",
        ),
        (
            "move to a dat call",
            BUFFER,
            "ViewBuffer { held: source, }",
            "consume(held: source);",
            "MoveFrozen",
        ),
        (
            "mutate a field",
            PLAIN,
            "ViewPlain { held: plain, }",
            "plain.number = 5;",
            "FieldBorrowConflict",
        ),
        (
            "move a whole struct",
            PLAIN,
            "ViewPlain { held: plain, }",
            "erg other = plain;",
            "MoveFrozen",
        ),
        (
            "nested literal",
            BUFFER,
            "Outer { view: ViewBuffer { held: source, }, }",
            "drop(source);",
            "DropFrozen",
        ),
        (
            "assigned later",
            BUFFER,
            "ViewBuffer { held: source, }",
            "erg again = source;",
            "MoveFrozen",
        ),
    ] {
        let error = analyze_main(&format!("{declare}erg holder = {build}; {action}"))
            .expect_err(&format!("{label}: the source must stay frozen"));
        assert!(format!("{error:?}").starts_with(expected), "{label}: {error:?}");
    }
}

/// REQ-VIEW-0012
#[test]
fn an_abs_field_freezes_the_owner_of_the_field_it_is_built_from() {
    let error = analyze_main(
        "erg owner = OwnPlain { inner: Plain { number: 1, }, }; erg holder = ViewPlain { held: owner.inner, }; drop(owner);",
    )
    .expect_err("a field view freezes its owner");
    assert!(matches!(error, SemanticErrorKind::DropFrozen { name, .. } if name == "owner"));
}

/// REQ-VIEW-0012
#[test]
fn an_abs_field_view_ends_with_the_block_of_its_holder() {
    for (label, body) in [
        (
            "inner block",
            "erg source: Buffer = Buffer[4]; { erg holder = ViewBuffer { held: source, }; } drop(source);",
        ),
        (
            "inner block then move",
            "erg source: Buffer = Buffer[4]; { erg holder = ViewBuffer { held: source, }; } erg other = source; drop(other);",
        ),
    ] {
        analyze_main(body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-VIEW-0045
#[test]
fn an_abs_field_still_allows_reading_and_sharing_the_source() {
    for (label, body) in [
        (
            "read through the owner",
            "erg plain = Plain { number: 1, }; erg holder = ViewPlain { held: plain, }; println(int: plain.number); println(int: holder.held.number);",
        ),
        (
            "two holders",
            "erg plain = Plain { number: 1, }; erg first = ViewPlain { held: plain, }; erg second = ViewPlain { held: plain, }; println(int: plain.number);",
        ),
        ("fresh value", "erg holder = ViewPlain { held: Plain { number: 1, }, }; println(int: 1);"),
        (
            "drop after the last use of the block",
            "erg source: Buffer = Buffer[4]; erg holder = ViewBuffer { held: source, }; println(int: 1);",
        ),
    ] {
        analyze_main(body).unwrap_or_else(|error| panic!("{label}: {error:?}"));
    }
}

/// REQ-VIEW-0030
#[test]
fn an_abs_field_passes_on_a_view_and_rejects_a_stored_loan() {
    let source = format!(
        "{PRELUDE}verb forward(abs source: Buffer) {{ erg holder = ViewBuffer {{ held: source, }}; }} verb main() {{ }}"
    );
    let (tokens, _) = scan(&source);
    analyze(&parse(tokens).expect("source should parse"))
        .expect("an abs parameter is already a view");
    let source = format!(
        "{PRELUDE}verb store(ins source: Buffer) {{ erg holder = ViewBuffer {{ held: source, }}; }} verb main() {{ }}"
    );
    let (tokens, _) = scan(&source);
    let error = analyze(&parse(tokens).expect("source should parse"))
        .expect_err("a call-scope loan cannot be stored in a field")
        .kind;
    assert!(matches!(error, SemanticErrorKind::EscapingLoan { name } if name == "source"));
}

#[test]
fn an_abs_enum_payload_freezes_its_source_like_an_abs_field() {
    for (label, construct) in [
        ("bare", "Option[abs Buffer].Some(source)"),
        ("explicit ref", "Option[abs Buffer].Some(ref source)"),
    ] {
        let error = analyze_main(&format!("{BUFFER}erg holder = {construct}; drop(source);"))
            .expect_err(label);
        assert!(
            matches!(error, SemanticErrorKind::DropFrozen { name, .. } if name == "source"),
            "{label}"
        );
    }
    analyze_main(&format!(
        "{BUFFER}erg holder = Option[abs Buffer].Some(source); erg seen = case abs holder {{ Option.Some(_) => 1, Option.None => 0, }}; println(int: 1);"
    ))
    .expect("an abs payload leaves its source alive");
    analyze_main(&format!(
        "{BUFFER}{{ erg holder = Option[abs Buffer].Some(source); erg seen = case abs holder {{ Option.Some(_) => 1, Option.None => 0, }}; }} drop(source);"
    ))
    .expect("the view ends with the holder's block");
}

/// REQ-VIEW-0015
#[test]
fn an_abs_field_of_a_scalar_type_is_rejected_at_the_declaration() {
    let source = "struct ViewCount { abs held: Int, } verb main() { erg count: Int = 1; \
erg holder = ViewCount { held: count, }; println(int: count); }";
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let error = analyze(&parse(tokens).expect("source should parse"))
        .expect_err("a scalar has no view")
        .kind;
    assert!(matches!(
        error,
        SemanticErrorKind::ScalarViewField { struct_name, field, type_name }
            if struct_name == "ViewCount" && field == "held" && type_name == "Int"
    ));
}

/// REQ-VIEW-0014, BUG-0209
#[test]
fn an_abs_field_creates_no_erg_dat_or_ins_participant() {
    let verbs = "verb take(dat held: Buffer) { drop(held); } verb fill(ins held: Buffer) { held[0] = 7; } \
                 struct Bytes { erg data: Buffer, } struct ViewBytes { abs held: Bytes, } \
                 verb fill_slot(ins slot: u8) { slot = 1u8; } ";
    let holder = "erg holder = ViewBuffer { held: source, };";
    for (label, declare, action, expected) in [
        ("erg binding", holder, "erg other = holder.held;", "E1010"),
        ("dat argument", holder, "take(held: dat holder.held);", "E1010"),
        ("ins argument", holder, "fill(held: ins holder.held);", "E1095"),
        (
            "ins argument through a nested holder",
            "erg outer = Outer { view: ViewBuffer { held: source, }, };",
            "fill(held: ins outer.view.held);",
            "E1095",
        ),
        (
            "ins argument of a field under the abs field",
            "erg bytes = Bytes { data: Buffer[2], }; erg holder = ViewBytes { held: bytes, };",
            "fill(held: ins holder.held.data);",
            "E1095",
        ),
        (
            "ins argument of an element under the abs field",
            holder,
            "fill_slot(slot: ins holder.held[0]);",
            "E1095",
        ),
        (
            "ins argument of a field the binding owns",
            "erg bytes = Bytes { data: Buffer[2], };",
            "fill(held: ins bytes.data);",
            "accepted",
        ),
    ] {
        let source = format!("{PRELUDE}{verbs}verb main() {{ {BUFFER}{declare} {action} }}");
        let (tokens, errors) = scan(&source);
        assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
        let found = match analyze(&parse(tokens).expect("source should parse")) {
            Ok(_) => "accepted".to_owned(),
            Err(error) => actus::diagnostics::semantic_diagnostic(&error).code().to_owned(),
        };
        assert_eq!(found, expected, "{label}");
    }
}
