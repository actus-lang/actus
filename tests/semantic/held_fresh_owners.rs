//! The fresh owners that an `abs` binding holds (ADR-0146 [B8], bugs #216): the owned result of
//! a role method, a branch that ends with an owner it declares, and a branch whose value is a
//! `?` make a fresh owner like `Buffer[1]` and `make()` do. An `if` or `case` that mixes such a
//! branch with a view is rejected with `E1061`, and one whose branches all make fresh owners, or
//! all yield views, is accepted.

use crate::explicit_receiver_parity::assert_outcome;

const PRELUDE: &str = "struct Factory { size: Int, } \
role Maker { verb produce(abs self: Self) -> Buffer; } \
perform Maker for Factory { verb produce(abs self: Factory) -> Buffer { return Buffer[2]; } } \
verb make() -> Buffer { return Buffer[3]; } \
verb make_result() -> Result[Buffer, Int] { return Ok(Buffer[2]); } \
verb check() -> Result[Int, Int] { return Ok(1); } ";

const FIRST: &str = "raw_slice(buffer: abs buffer, start: 0, length: 1)";
const SECOND: &str = "raw_slice(buffer: abs other, start: 0, length: 1)";

/// A program whose verb `run` owns `buffer`, `other` and `factory`, has a `flag`, may use `?`,
/// and runs `body`, where `FIRST` and `SECOND` stand for views of `buffer` and of `other`.
fn in_run(body: &str) -> String {
    let body = body.replace("FIRST", FIRST).replace("SECOND", SECOND);
    format!(
        "{PRELUDE}verb run(erg flag: Bool) -> Result[Int, Int] {{ erg buffer = Buffer[4]; \
         erg other = Buffer[4]; erg factory = Factory {{ size: 1, }}; {body} \
         return Ok(0); }} \
         verb main() -> Int {{ erg result = run(flag: true); \
         return case result {{ Result.Ok(n) => n, Result.Err(e) => e, }}; }}"
    )
}

/// The diagnostic that analysing `source` reports: its code, the byte offset it points at and
/// its message.
fn rejection(source: &str) -> (String, usize, String) {
    let (tokens, errors) = actus::lexer::scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let program = actus::parser::parse(tokens).expect("the program should parse");
    let error = actus::semantic::analyze(&program).expect_err("the program should be rejected");
    let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
    (diagnostic.code().to_owned(), error.span.start, diagnostic.message().to_owned())
}

/// The `E1061` message of an `abs` binding `view` of an `if` or `case` that mixes a fresh owner
/// and a view.
fn mixed_message(keyword: &str) -> String {
    format!(
        "the branches of this `{keyword}` leave `view` in different states: on one path it holds \
         a fresh value that only `view` holds and that its scope releases, on another it only \
         observes a value another owner holds; write the difference, for example an `erg` binding \
         that owns the fresh value and an `abs` binding for the view"
    )
}

/// A branch that ends with an owner it declares, a branch whose value is a `?` and the owned
/// result of a role method make a fresh owner, so beside a branch that yields a view they leave
/// the binding in different states (bug #216).
///
/// REQ-VIEW-0094, REQ-CLEAN-0082, REQ-CLEAN-0024, REQ-CLEAN-0047, REQ-CLEAN-0096, BUG-0216
#[test]
fn an_abs_binding_of_an_owner_made_in_a_branch_beside_a_view_is_rejected() {
    let cases = [
        ("abs view = ref if flag { erg made = make(); made } else { ref buffer };", "if flag"),
        ("abs view = ref if flag { make_result()? } else { ref buffer };", "if flag"),
        ("abs view = ref if flag { make_result()? } else { FIRST };", "if flag"),
        ("abs view = ref case flag { true => make_result()?, false => ref buffer, };", "case flag"),
        ("abs view = ref if flag { produce(self: abs factory) } else { ref buffer };", "if flag"),
        (
            "abs view = ref case flag { true => { if flag { make_result()?; } else { make(); } }, false => ref buffer, };",
            "case flag",
        ),
    ];
    for (body, construct) in cases {
        let source = in_run(&format!("{body} println(int: view[0]);"));
        let (code, start, message) = rejection(&source);
        assert_eq!(code, "E1061", "{body}: {message}");
        assert!(source[start..].starts_with(construct), "{body}: points at {}", &source[start..]);
        let keyword = construct.split(' ').next().unwrap_or(construct);
        assert_eq!(message, mixed_message(keyword), "{body}");
    }
}

/// The owned result of a role method is a fresh owner that the binding's scope releases, alone or
/// as every branch of an `if` or `case`, and so is a branch that ends with an owner it declares.
///
/// REQ-CLEAN-0082, REQ-CLEAN-0096, BUG-0216
#[test]
fn an_abs_binding_whose_branches_all_make_fresh_owners_is_accepted() {
    for body in [
        "abs view = ref produce(self: abs factory);",
        "abs view = ref if flag { produce(self: abs factory) } else { make() };",
        "abs view = ref case flag { true => make(), false => produce(self: abs factory), };",
        "abs view = ref if flag { erg made = make(); made } else { make() };",
        "abs view = ref if flag { make_result()? } else { make() };",
        "abs view = ref case flag { true => { if flag { make_result()?; } else { make(); } }, false => make(), };",
    ] {
        assert_outcome(body, &in_run(&format!("{body} println(int: view[0]);")), "accepted");
    }
}

/// A `?` on its own, or in an arm whose branches all yield views, leaves nothing for the binding
/// to release and is accepted like the same value without the `?`.
///
/// REQ-VIEW-0094, REQ-CLEAN-0082, REQ-CLEAN-0047, BUG-0216
#[test]
fn an_abs_binding_of_a_try_or_of_branches_that_all_yield_views_is_accepted() {
    for body in [
        "abs view = ref make_result()?;",
        "abs view = ref if flag { check()?; FIRST } else { SECOND };",
    ] {
        assert_outcome(body, &in_run(&format!("{body} println(int: view[0]);")), "accepted");
    }
}

/// A program whose verb `run` observes a value of the type `Sheet` or a part of one, as `body`
/// says, beside the owner `other` of the verb.
fn with_sheets(body: &str) -> String {
    format!(
        "struct Sheet {{ size: Int, erg page: Buffer, }} struct Desk {{ abs page: Buffer, }} \
         enum Tray {{ Full(Sheet), Empty, }} \
         verb sheet() -> Sheet {{ return Sheet {{ size: 1, page: Buffer[3], }}; }} \
         verb run(erg flag: Bool, dat tray: Tray) -> Int {{ erg other = sheet(); {body} \
         return 0; }} \
         verb main() -> Int {{ erg tray = Tray.Empty; return run(flag: true, tray: dat tray); }}"
    )
}

/// A part of an owner that a branch declares, or that its pattern binds, leaves the branch as a
/// fresh owner, so beside a branch that observes it is rejected as the whole owner is.
///
/// REQ-CLEAN-0097, REQ-VIEW-0094
#[test]
fn a_part_of_an_owner_made_in_a_branch_is_a_fresh_owner() {
    let beside = [
        ("if", "abs view = ref if flag { erg made = sheet(); made.page } else { other.page };"),
        ("if", "abs view = ref (if flag { erg made = sheet(); made } else { other }).page;"),
        (
            "case",
            "abs view = ref case flag { true => { erg made = sheet(); made.page; }, \
             false => { other.page; }, };",
        ),
        (
            "case",
            "abs view = ref case dat tray { Tray.Full(kept) => kept.page, \
             Tray.Empty => other.page, };",
        ),
    ];
    for (keyword, body) in beside {
        let (code, _, message) = rejection(&with_sheets(body));
        assert_eq!((code.as_str(), message), ("E1061", mixed_message(keyword)), "{body}");
    }
    let field = "erg desk = Desk { page: if flag { erg made = sheet(); made.page } else { \
                 other.page }, };";
    assert_eq!(rejection(&with_sheets(field)).0, "E1160");
    let sizes = "abs view = ref if flag { erg made = sheet(); made.size } else { other.size };";
    assert_outcome("a scalar part", &with_sheets(sizes), "accepted");
}

/// A temporary of a type with a drop contract needs a scope that ends it. The contract is one of
/// an instance: a `Row[Int]` has it, a `Row[Bool]` does not, and a `Row[T]` of a generic verb may.
///
/// REQ-CLEAN-0102, REQ-VIEW-0094, REQ-VIEW-0098
/// GitHub issue #375
#[test]
fn a_temporary_is_an_owner_where_its_own_type_has_a_drop_contract() {
    let declared = "struct Row[T] { n: Int, } struct See[T] { abs r: Row[T], } \
        perform Drop for Row[Int] { verb drop(ins self: Row[Int]) { println(int: self.n); } }";
    let field = "erg s = See[ROW] { r: Row[ROW] { n: 1, }, };";
    let branch = "erg o = Row[ROW] { n: 1, }; \
        abs v = ref if flag { Row[ROW] { n: 2, } } else { o };";
    for (body, code) in [(field, "E1160"), (branch, "E1061")] {
        let main = "verb main() -> Int { return 0; }";
        let run = |row: &str| {
            let body = body.replace("ROW", row);
            let parameter = if row == "T" { "[T]" } else { "" };
            format!("{declared} verb run{parameter}(erg flag: Bool) {{ {body} }} {main}")
        };
        assert_eq!(rejection(&run("Int")).0, code, "{body}");
        assert_eq!(rejection(&run("T")).0, code, "{body}");
        assert_outcome("a type without a contract", &run("Bool"), "accepted");
    }
}

/// The paths of a conditional do not end a resource apart, wherever a value of its type holds it:
/// in a field, a payload or an element. A resource that only the type names is not held.
///
/// REQ-CLEAN-0103, REQ-VIEW-0094
/// GitHub issue #376
#[test]
fn a_type_holds_the_resource_of_its_fields_and_not_of_its_name() {
    let outcome = |field: &str, code: &str| {
        let program = format!(
            "enum Kept[U] {{ Full(U), Empty, }} struct Row[T] {{ n: Int, {field} }} \
             verb run(dat a: Row[Buffer], dat b: Row[Buffer], erg flag: Bool) {{ \
             abs v = ref if flag {{ erg made = a; made }} else {{ b }}; }} \
             verb main() -> Int {{ return 0; }}"
        );
        assert_outcome(field, &program, code);
    };
    for held in ["erg h: T,", "erg h: Kept[T],", "erg h: Array[Option[T], 2],"] {
        outcome(held, "E1061");
    }
    outcome("", "accepted");
}
