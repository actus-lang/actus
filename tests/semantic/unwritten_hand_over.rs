//! An argument to an `erg` or `dat` parameter that is a binding or a field
//! path of a non-scalar value must be written with its role (ADR-0060,
//! bug #152): the call hands the value over, and the role says so. A scalar is
//! a value (ADR-0126) and a fresh owned value belongs to nobody else
//! (ADR-0129), so neither needs it. The receiver of `x.verb()` is exempt.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{SemanticError, SemanticErrorKind, analyze};

const PRELUDE: &str = "meta copy struct Plain { x: Int, } \
struct Holder { erg payload: Buffer, } struct Pair { number: Int, label: Int, } \
enum Slot { Full(Int), Empty, } \
verb dat_buffer(dat b: Buffer) { drop(b); } verb erg_buffer(erg b: Buffer) { drop(b); } \
verb dat_holder(dat h: Holder) { drop(h); } verb erg_holder(erg h: Holder) { drop(h); } \
verb dat_slot(dat s: Slot) -> Int { return 1; } verb erg_pair(erg p: Pair) -> Int { return 1; } \
verb dat_plain(dat p: Plain) -> Int { return p.x; } verb erg_plain(erg p: Plain) -> Int { return p.x; } \
verb dat_int(dat n: Int) -> Int { return n; } verb erg_int(erg n: Int) -> Int { return n; } \
verb dat_pair(dat p: Pair) -> Int { return 1; } \
verb dat_self(dat self: Holder) { drop(self); } \
verb generic_dat[T](dat item: T) { } verb generic_erg[T](erg item: T) { } \
verb make_pair() -> Pair { return Pair { number: 1, label: 2, }; } \
verb make_buffer() -> Buffer { return Buffer[2]; } ";

fn analyze_main(body: &str) -> Result<(), SemanticError> {
    let source = format!("{PRELUDE}verb main() {{ {body} }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze(&parse(tokens).expect("source should parse")).map(|_| ())
}

fn accepted(label: &str, body: &str) {
    if let Err(error) = analyze_main(body) {
        panic!("{label}: must be accepted, found {:?}", error.kind);
    }
}

fn rejected_without_role(label: &str, body: &str, callee: &str, parameter: &str) {
    let error =
        analyze_main(body).expect_err(&format!("{label}: an omitted role must be rejected"));
    assert!(
        matches!(
            &error.kind,
            SemanticErrorKind::InvalidArgumentRole { callee: found, parameter: name, .. }
                if found == callee && name == parameter
        ),
        "{label}: {:?}",
        error.kind
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_dat_parameter_rejects_an_omitted_role_for_a_buffer_binding() {
    rejected_without_role(
        "buffer",
        "erg b: Buffer = Buffer[2]; dat_buffer(b: b);",
        "dat_buffer",
        "b",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_dat_parameter_rejects_an_omitted_role_for_a_struct_binding() {
    rejected_without_role(
        "struct",
        "erg h = Holder { payload: Buffer[1], }; dat_holder(h: h);",
        "dat_holder",
        "h",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_dat_parameter_rejects_an_omitted_role_for_an_enum_binding() {
    rejected_without_role("enum", "erg s = Slot.Full(1); dat_slot(s: s);", "dat_slot", "s");
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_dat_parameter_rejects_an_omitted_role_for_a_field_path() {
    rejected_without_role(
        "field path",
        "erg h = Holder { payload: Buffer[1], }; dat_buffer(b: h.payload);",
        "dat_buffer",
        "b",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_positional_dat_argument_is_judged_like_a_named_one() {
    rejected_without_role(
        "positional",
        "erg b: Buffer = Buffer[2]; dat_buffer(b);",
        "dat_buffer",
        "b",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn an_erg_parameter_rejects_an_omitted_role_for_a_buffer_binding() {
    rejected_without_role(
        "buffer",
        "erg b: Buffer = Buffer[2]; erg_buffer(b: b);",
        "erg_buffer",
        "b",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn an_erg_parameter_rejects_an_omitted_role_for_a_struct_binding() {
    rejected_without_role(
        "struct",
        "erg p = Pair { number: 1, label: 2, }; erg_pair(p: p);",
        "erg_pair",
        "p",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn the_explicit_receiver_form_needs_the_role() {
    rejected_without_role(
        "self:",
        "erg h = Holder { payload: Buffer[1], }; dat_self(self: h);",
        "dat_self",
        "self",
    );
    accepted(
        "self: with the role",
        "erg h = Holder { payload: Buffer[1], }; dat_self(self: dat h);",
    );
}

/// REQ-OWN-0078, REQ-OWN-0079, BUG-0152
#[test]
fn the_method_call_form_is_rejected_instead_of_exempt() {
    let error = analyze_main("erg h = Holder { payload: Buffer[1], }; h.dat_self();")
        .expect_err("the method spelling does not call a verb");
    assert!(matches!(error.kind, SemanticErrorKind::DottedCallForm { .. }), "{:?}", error.kind);
    assert_eq!(actus::diagnostics::semantic_diagnostic(&error).code(), "E1152");
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_generic_parameter_is_judged_by_the_type_of_the_argument() {
    rejected_without_role(
        "dat generic with a buffer",
        "erg b: Buffer = Buffer[2]; generic_dat(item: b);",
        "generic_dat",
        "item",
    );
    rejected_without_role(
        "erg generic with a struct",
        "erg p = Plain { x: 1, }; generic_erg(item: p);",
        "generic_erg",
        "item",
    );
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_scalar_needs_no_role_whatever_its_shape() {
    for (label, body) in [
        ("binding", "erg n: Int = 1; erg r = dat_int(n: n);"),
        ("binding to erg", "erg n: Int = 1; erg r = erg_int(n: n);"),
        ("expression", "erg n: Int = 1; erg r = dat_int(n: n + 1);"),
        ("field read", "erg p = Pair { number: 1, label: 2, }; erg r = dat_int(n: p.number);"),
        (
            "field read to erg",
            "erg p = Pair { number: 1, label: 2, }; erg r = erg_int(n: p.label);",
        ),
        ("generic scalar", "erg n: Int = 1; generic_dat(item: n);"),
        ("generic scalar to erg", "erg n: Int = 1; generic_erg(item: n);"),
    ] {
        accepted(label, body);
    }
}

/// REQ-OWN-0078, BUG-0152
#[test]
fn a_fresh_owned_value_needs_no_role() {
    for (label, body) in [
        ("struct literal", "erg r = dat_pair(p: Pair { number: 1, label: 2, });"),
        ("struct literal to erg", "erg r = erg_pair(p: Pair { number: 1, label: 2, });"),
        ("call result", "erg r = dat_pair(p: make_pair());"),
        ("call result buffer", "dat_buffer(b: make_buffer());"),
        ("enum constructor", "erg r = dat_slot(s: Slot.Full(1));"),
        ("enum unit variant", "erg r = dat_slot(s: Slot.Empty);"),
        ("Ok constructor", "erg r: Result[Int, Int] = Result[Int, Int].Ok(1); drop(r);"),
    ] {
        accepted(label, body);
    }
}
