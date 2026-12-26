//! An expression that produces a fresh owned value is accepted as an `erg` or
//! `dat` argument exactly where a binding of that value would be (ADR-0129,
//! bug #133): nobody else holds it, so nothing is moved out of and nothing is
//! frozen. A view, an element or field read out of an owner and a name keep
//! their rules.
use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::analyze;

const PRELUDE: &str = "meta copy struct Plain { x: Int, } \
struct Holder { erg bytes: Buffer, } struct Pair { erg first: Holder, erg second: Holder, } \
enum Slot { Full(Int), Empty, } struct Wrapper[T] { erg item: T, } \
meta copy pack Control { erg storage: u32; layout little; fields { erg enabled: u1 at 0; abs _reserved: u31 at 1 = 0; } } \
verb erg_plain(erg p: Plain) -> Int { return p.x; } verb dat_plain(dat p: Plain) -> Int { return p.x; } \
verb erg_holder(erg h: Holder) -> Int { return 1; } verb dat_holder(dat h: Holder) -> Int { return 1; } \
verb erg_pair(erg p: Pair) -> Int { return 1; } \
verb erg_slot(erg s: Slot) -> Int { return 1; } verb dat_slot(dat s: Slot) -> Int { return 1; } \
verb erg_control(erg c: Control) -> Int { return 1; } verb dat_control(dat c: Control) -> Int { return 1; } \
verb erg_array(erg a: Array[Int, 2]) -> Int { return 1; } verb dat_array(dat a: Array[Int, 2]) -> Int { return 1; } \
verb erg_wrapper(erg w: Wrapper[Buffer]) -> Int { return 1; } \
verb dat_wrapper(dat w: Wrapper[Buffer]) -> Int { return 1; } \
verb generic_erg[T](erg w: Wrapper[T]) -> Int { return 1; } \
verb generic_dat[T](dat w: Wrapper[T]) -> Int { return 1; } \
verb make_plain() -> Plain { return Plain { x: 2, }; } \
verb make_holder() -> Holder { return Holder { bytes: Buffer[2], }; } \
verb view_plain(abs p: Plain) -> abs Plain { return p; } ";

/// The code and message of the diagnostic that `body` raises, or `None` when
/// it analyzes cleanly.
fn analyze_main(body: &str) -> Option<(String, String)> {
    let source = format!("{PRELUDE}verb main() -> Int {{ {body} return 0; }}");
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let error = analyze(&parse(tokens).expect("source should parse")).err()?;
    let rendered = actus::diagnostics::semantic_diagnostic(&error);
    Some((rendered.code().to_owned(), rendered.message().to_owned()))
}

fn accepted(label: &str, body: &str) {
    if let Some((code, message)) = analyze_main(body) {
        panic!("{label}: must be accepted, found {code}: {message}");
    }
}

fn rejected(label: &str, body: &str, expected_code: &str) -> String {
    let (code, message) = analyze_main(body).unwrap_or_else(|| panic!("{label}: must be rejected"));
    assert_eq!(code, expected_code, "{label}: {message}");
    message
}

/// REQ-OWN-0038
#[test]
fn an_erg_parameter_accepts_a_fresh_owned_value() {
    for (label, body) in [
        ("struct literal", "erg r = erg_plain(p: erg Plain { x: 1, });"),
        (
            "struct literal with a resource",
            "erg r = erg_holder(h: erg Holder { bytes: Buffer[2], });",
        ),
        (
            "nested struct literal",
            "erg r = erg_pair(p: erg Pair { first: make_holder(), second: Holder { bytes: Buffer[1], }, });",
        ),
        ("pack literal", "erg r = erg_control(c: erg Control { storage: 0u32, });"),
        ("enum payload", "erg r = erg_slot(s: erg Slot.Full(1));"),
        ("enum unit variant", "erg r = erg_slot(s: erg Slot.Empty);"),
        ("array literal", "erg r = erg_array(a: erg Array[Int, 2]());"),
        ("owned call", "erg r = erg_plain(p: erg make_plain());"),
        ("owned call with a resource", "erg r = erg_holder(h: erg make_holder());"),
        ("explicit copy", "erg q = Plain { x: 1, }; erg r = erg_plain(p: erg copy(value: abs q));"),
        ("generic struct", "erg r = erg_wrapper(w: erg Wrapper[Buffer] { item: Buffer[1], });"),
        ("generic verb", "erg r = generic_erg(w: erg Wrapper[Int] { item: 1, });"),
    ] {
        accepted(label, body);
    }
}

/// REQ-OWN-0038
#[test]
fn a_dat_parameter_accepts_a_fresh_owned_value() {
    for (label, body) in [
        ("struct literal", "erg r = dat_plain(p: dat Plain { x: 1, });"),
        (
            "struct literal with a resource",
            "erg r = dat_holder(h: dat Holder { bytes: Buffer[2], });",
        ),
        ("pack literal", "erg r = dat_control(c: dat Control { storage: 0u32, });"),
        ("enum payload", "erg r = dat_slot(s: dat Slot.Full(1));"),
        ("enum unit variant", "erg r = dat_slot(s: dat Slot.Empty);"),
        ("array literal", "erg r = dat_array(a: dat Array[Int, 2]());"),
        ("owned call", "erg r = dat_plain(p: dat make_plain());"),
        ("owned call with a resource", "erg r = dat_holder(h: dat make_holder());"),
        ("explicit copy", "erg q = Plain { x: 1, }; erg r = dat_plain(p: dat copy(value: abs q));"),
        ("generic struct", "erg r = dat_wrapper(w: dat Wrapper[Buffer] { item: Buffer[1], });"),
        ("generic verb", "erg r = generic_dat(w: dat Wrapper[Int] { item: 1, });"),
    ] {
        accepted(label, body);
    }
}

/// The result of a role method belongs to nobody else, as the one of a verb: a receiver of any
/// kind gives it, and a parameter of any call takes it. A result declared `abs` stays a view.
///
/// REQ-OWN-0038, REQ-OWN-0041
/// GitHub issue #370
#[test]
fn an_owned_result_of_a_role_method_is_a_fresh_owned_value() {
    let judged =
        |body: &str| analyze_main(&format!("{body} return 0; }} {RENEWING} verb rest() -> Int {{"));
    for body in [
        "erg h = make_holder(); erg r = dat_holder(h: dat renew(self: abs h));",
        "erg h = make_holder(); erg r = erg_holder(h: erg renew(self: abs h));",
        "erg h = make_holder(); erg r = dat_holder(h: dat pass(self: dat h));",
        "erg r = dat_holder(h: dat renew(self: abs renew(self: abs make_holder())));",
        "erg h = make_holder(); erg r = keeps(self: 3, h: dat renew(self: abs h));",
        "erg h = make_holder(); erg r = twice(x: abs h);",
    ] {
        assert_eq!(judged(body), None, "{body}");
    }
    for (body, expected) in [
        ("erg h = make_holder(); erg r = dat_holder(h: dat show(self: abs h));", "E1010"),
        ("erg h = make_holder(); erg r = erg_holder(h: erg show(self: abs h));", "E1016"),
    ] {
        assert_eq!(judged(body).map(|(code, _)| code).as_deref(), Some(expected), "{body}");
    }
}

const RENEWING: &str = "role Renew { verb renew(abs self: Self) -> Holder; \
verb pass(dat self: Self) -> Holder; verb show(abs self: Self) -> abs Holder; } \
perform Renew for Holder { verb renew(abs self: Holder) -> Holder { return make_holder(); } \
verb pass(dat self: Holder) -> Holder { return self; } \
verb show(abs self: Holder) -> abs Holder { return self; } } \
role Keep { verb keeps(abs self: Self, dat h: Holder) -> Int; } \
perform Keep for Int { verb keeps(abs self: Int, dat h: Holder) -> Int { return self; } } \
verb twice[T: Renew](abs x: T) -> Int { return dat_holder(h: dat renew(self: abs x)) + \
erg_holder(h: erg renew(self: abs x)); } ";

/// REQ-OWN-0041
#[test]
fn an_erg_parameter_rejects_a_value_somebody_else_holds() {
    for (label, body) in [
        ("ref view", "erg q = Plain { x: 1, }; erg r = erg_plain(p: erg ref q);"),
        ("abs binding", "erg q = Plain { x: 1, }; abs v = ref q; erg r = erg_plain(p: erg v);"),
        ("abs result", "erg q = Plain { x: 1, }; erg r = erg_plain(p: erg view_plain(p: abs q));"),
        (
            "if with a view branch",
            "erg q = Plain { x: 1, }; erg c: Int = 1; erg r = erg_plain(p: erg if c == 1 { make_plain() } else { view_plain(p: abs q) });",
        ),
        (
            "if with fresh branches",
            "erg c: Int = 1; erg r = erg_plain(p: erg if c == 1 { make_plain() } else { Plain { x: 3, } });",
        ),
        (
            "case with fresh arms",
            "erg c: Int = 1; erg r = erg_slot(s: erg case c { 1 => Slot.Full(1), _ => Slot.Empty, });",
        ),
    ] {
        rejected(label, body, "E1016");
    }
}

/// REQ-OWN-0041
#[test]
fn a_dat_parameter_rejects_a_value_somebody_else_holds() {
    for (label, body) in [
        ("ref view", "erg q = Plain { x: 1, }; erg r = dat_plain(p: dat ref q);"),
        ("abs binding", "erg q = Plain { x: 1, }; abs v = ref q; erg r = dat_plain(p: dat v);"),
        ("abs result", "erg q = Plain { x: 1, }; erg r = dat_plain(p: dat view_plain(p: abs q));"),
        (
            "if with a view branch",
            "erg q = Plain { x: 1, }; erg c: Int = 1; erg r = dat_plain(p: dat if c == 1 { make_plain() } else { view_plain(p: abs q) });",
        ),
        (
            "if with fresh branches",
            "erg c: Int = 1; erg r = dat_plain(p: dat if c == 1 { make_plain() } else { Plain { x: 3, } });",
        ),
        (
            "case with fresh arms",
            "erg c: Int = 1; erg r = dat_slot(s: dat case c { 1 => Slot.Full(1), _ => Slot.Empty, });",
        ),
    ] {
        rejected(label, body, "E1010");
    }
}

/// REQ-OWN-0041
#[test]
fn an_element_read_out_of_an_owner_keeps_the_copy_rule() {
    let array = "erg xs: Array[Plain, 2] = Array[Plain, 2](); ";
    for (label, call) in [
        ("erg argument", "erg r = erg_plain(p: erg xs[0u32]);"),
        ("dat argument", "erg r = dat_plain(p: dat xs[0u32]);"),
    ] {
        let message = rejected(label, &format!("{array}{call}"), "E1010");
        assert!(message.contains("copy(value: abs xs[0u32])"), "{label}: {message}");
    }
}

/// REQ-OWN-0041
#[test]
fn a_field_read_out_of_a_view_keeps_the_copy_rule() {
    let source = format!(
        "{PRELUDE}struct Wide {{ erg inner: Plain, }} \
verb read(abs w: Wide) -> Int {{ return dat_plain(p: dat w.inner); }} verb main() {{ }}"
    );
    let (tokens, errors) = scan(&source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    let error = analyze(&parse(tokens).expect("source should parse"))
        .expect_err("a field of a view cannot be given away");
    let rendered = actus::diagnostics::semantic_diagnostic(&error);
    assert_eq!(rendered.code(), "E1010", "{}", rendered.message());
    assert!(rendered.message().contains("copy(value: abs w.inner)"), "{}", rendered.message());
}

/// REQ-OWN-0041
#[test]
fn a_name_keeps_its_move_rules() {
    let message = rejected(
        "use after the move",
        "erg q = Plain { x: 1, }; erg a = dat_plain(p: dat q); erg b = dat_plain(p: dat q);",
        "E1005",
    );
    assert!(message.contains("`q`"), "{message}");
    accepted(
        "bound value moves once",
        "erg q = Holder { bytes: Buffer[1], }; erg a = dat_holder(h: dat q);",
    );
}

/// REQ-DIAG-0005
#[test]
fn the_dat_message_names_the_construct_it_rejects() {
    let cases = [
        ("erg q = Plain { x: 1, }; erg r = dat_plain(p: dat ref q);", "ref view"),
        (
            "erg q = Plain { x: 1, }; erg r = dat_plain(p: dat view_plain(p: abs q));",
            "abs result of view_plain",
        ),
    ];
    for (body, construct) in cases {
        let message = rejected(construct, body, "E1010");
        assert!(message.contains(construct), "{message}");
        assert!(!message.contains("`expression`"), "{message}");
    }
}

/// REQ-OWN-0040
#[test]
fn an_if_or_case_binding_is_accepted_and_passed_by_name() {
    accepted(
        "if binding",
        "erg c: Int = 1; erg h = if c == 1 { make_plain() } else { Plain { x: 3, } }; erg r = erg_plain(p: erg h);",
    );
}

/// REQ-OWN-0040
#[test]
fn the_dat_message_names_an_if_or_a_case() {
    for (body, construct) in [
        (
            "erg c: Int = 1; erg r = dat_plain(p: dat if c == 1 { make_plain() } else { make_plain() });",
            "`if expression`",
        ),
        (
            "erg c: Int = 1; erg r = dat_slot(s: dat case c { 1 => Slot.Empty, _ => Slot.Empty, });",
            "`case expression`",
        ),
    ] {
        let message = rejected(construct, body, "E1010");
        assert!(message.contains(construct), "{message}");
    }
}

/// The role is written, and what the call gives must not outlive the value that it observes.
///
/// REQ-OWN-0105
#[test]
fn a_view_of_a_fresh_value_does_not_leave_the_call() {
    for (label, body) in [
        ("view", "abs p = ref view_plain(p: abs make_plain());"),
        ("field of a view", "erg n = view_plain(p: abs make_plain()).x;"),
        ("argument", "erg n = see_plain(p: abs view_plain(p: abs make_plain()));"),
        ("holder", "erg s = seen(p: abs make_plain());"),
        ("loan", "lend(p: ins make_plain());"),
        ("without its role", "erg n = see_plain(p: make_plain());"),
    ] {
        let body = format!("{body} return 0; }} {SEEING} verb rest() -> Int {{");
        rejected(label, &body, "E1016");
    }
    for (label, body) in [
        ("literal", "erg n = see_plain(p: abs Plain { x: 1, });"),
        ("call", "erg n = see_plain(p: abs make_plain());"),
        (
            "field",
            "erg n = see_holder(h: abs Pair { first: make_holder(), second: make_holder(), }.first);",
        ),
        ("buffer", "erg n = see_bytes(b: abs Buffer[4]);"),
    ] {
        accepted(label, &format!("{body} return 0; }} {SEEING} verb rest() -> Int {{"));
    }
}

const SEEING: &str = "struct Seen { abs it: Plain, n: Int, } \
verb see_plain(abs p: Plain) -> Int { return p.x; } \
verb see_holder(abs h: Holder) -> Int { return 1; } verb see_bytes(abs b: Buffer) -> Int { return 1; } \
verb seen(abs p: Plain) -> Seen { return Seen { it: p, n: 1, }; } verb lend(ins p: Plain) { }";
