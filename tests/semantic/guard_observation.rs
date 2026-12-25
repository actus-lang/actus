//! A `case` guard only observes (BUG-0287, ADR-0016, REQ-OWN-0011). A participant that is held
//! outside the guard cannot be handed over, released, assigned to or lent with `ins` in it,
//! wherever in the guard that is written: in the object of a field read, an argument, an index, a field or a payload
//! of a value the guard constructs, or a block of a conditional value. Before, the analysis
//! judged only the forms written as the operands of the guard and restored the states after it,
//! so a guard could hand an owner over that the verb then released again. What the guard makes
//! itself stays its own.

use actus::lexer::scan;
use actus::parser::parse;
use actus::semantic::{
    Analysis, GuardAction, GuardFault, OwnershipState, SemanticError, SemanticErrorKind,
    analyze_program,
};

const PRELUDE: &str = "struct Holder { erg buf: Buffer, id: Int, } \
struct Box2 { erg h: Holder, n: Int, } enum Wrap { Full(Holder), Empty, } \
struct Kept { erg w: Wrap, n: Int, } \
verb mk(erg n: Int) -> Holder { return Holder { buf: Buffer[8], id: n, }; } \
verb eat(dat h: Holder) -> Int { return 1; } verb same(dat h: Holder) -> Holder { return h; } \
verb hid(abs h: Holder) -> Int { return h.id; } verb seen(abs n: Int) -> Int { return n; } ";

/// The program whose verb `run` holds the holders `p` (handed to it) and `q`, the array
/// `cells` and the numbers `k` and `j`, and chooses an arm of `case k` with the guard `guard`.
fn program(guard: &str) -> String {
    format!(
        "{PRELUDE}verb run(dat p: Holder, erg k: Int) -> Int {{ erg q = mk(n: 7); \
         erg cells: Array[Int, 3] = Array[Int, 3](); erg j = 1; \
         case k {{ 1 if {guard} => {{ println(int: 55); }}, _ => {{}}, }}; \
         return hid(h: abs p) + hid(h: abs q) + cells[0] + j; }} verb main() {{}}"
    )
}

fn analysis(source: &str) -> Result<Analysis, SemanticError> {
    let (tokens, errors) = scan(source);
    assert!(errors.is_empty(), "unexpected lexer errors: {errors:?}");
    analyze_program(&parse(tokens).unwrap_or_else(|error| panic!("{source}: {error:?}")))
}

/// What the guard of the program `source` is rejected for: what it does, to which participant,
/// and the text the error points at.
fn fault_in(source: &str) -> (GuardAction, String, String) {
    let error = analysis(source).err().unwrap_or_else(|| panic!("accepted: {source}"));
    let code = actus::diagnostics::semantic_diagnostic(&error).code().to_owned();
    assert_eq!(code, "E1062", "{source}: {error:?}");
    let SemanticErrorKind::Guard(GuardFault { action, name }) = error.kind else {
        panic!("{source}: {error:?}")
    };
    (action, name, source[error.span.start..error.span.end].to_owned())
}

/// The participant that the guard `guard` is rejected for, and the text the error points at.
fn changed_by(guard: &str) -> (String, String) {
    let (_, name, place) = fault_in(&program(guard));
    (name, place)
}

/// The verbs that take a participant with `ins`: a verb, a role method, a verb of a type
/// parameter, and verbs that take a buffer and a number.
const LENDERS: &str = "struct Node { value: Int, } \
verb touch(ins h: Holder) -> Int { h.id = h.id + 1; return 1; } \
verb fill(ins b: Buffer) -> Int { return 1; } \
verb raise(ins n: Int) -> Int { n = n + 1; return 1; } \
role Bump { verb bump(ins self: Self) -> Int; } \
perform Bump for Holder { verb bump(ins self: Holder) -> Int { self.id = self.id + 1; return 1; } } \
verb through[T: Bump](ins t: T) -> Int { return bump(self: ins t); } ";

/// The program of `program` with the verbs of `LENDERS`, whose verb `run` also holds the
/// arena `ar` and the holder `r`, which is lent to it.
fn lending_program(guard: &str) -> String {
    format!(
        "{LENDERS}{PRELUDE}verb run(dat p: Holder, erg k: Int, ins r: Holder) -> Int {{ \
         erg q = mk(n: 7); erg cells: Array[Int, 3] = Array[Int, 3](); erg j = 1; \
         erg ar = Arena[64](); \
         case k {{ 1 if {guard} => {{ println(int: 55); }}, _ => {{}}, }}; \
         return hid(h: abs p) + hid(h: abs q) + hid(h: abs r) + cells[0] + j; }} verb main() {{}}"
    )
}

/// Checks that each guard of `guards` is rejected for the participant and at the text beside
/// it.
fn every_guard_is_rejected(guards: &[(&str, &str, &str)]) {
    for (guard, name, place) in guards {
        assert_eq!(changed_by(guard), ((*name).to_owned(), (*place).to_owned()), "{guard}");
    }
}

/// Checks that the guard `guard` is accepted and leaves every participant of the verb held.
fn observes(guard: &str) {
    let analysis = analysis(&program(guard)).unwrap_or_else(|error| panic!("{guard}: {error:?}"));
    for name in ["p", "q", "cells"] {
        let bindings = &analysis.model().bindings;
        let binding = bindings.iter().find(|binding| binding.name == name).expect(name);
        // `p` is read once more by the `return` behind the `case`, so it ends the verb held.
        assert_eq!(binding.ownership, OwnershipState::Active, "{name} after {guard}");
    }
}

/// An owner that the guard places into a value it constructs or hands to a verb is handed
/// over, in whatever position of the guard that stands.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_that_hands_an_owner_over_is_rejected() {
    every_guard_is_rejected(&[
        ("(Box2 { h: p, n: 1, }).n == 1", "p", "h: p"),
        ("(Kept { w: Wrap.Full(q), n: 1, }).n == 1", "q", "q"),
        ("(Holder { buf: q.buf, id: 1, }).id == 1", "q", "buf: q.buf"),
        ("same(h: dat p).id == 41", "p", "p"),
        ("(Box2 { h: same(h: dat p), n: 1, }).n == 1", "p", "p"),
        ("(Box2 { h: mk(n: eat(h: dat p)), n: 1, }).n == 1", "p", "p"),
        ("(Box2 { h: mk(n: cells[eat(h: dat p)]), n: 1, }).n == 1", "p", "p"),
        ("(Holder { buf: Buffer[eat(h: dat p)], id: 1, }).id == 1", "p", "p"),
        ("((Box2 { h: p, n: 1, }).n as i64) == 1i64", "p", "h: p"),
        ("!((Box2 { h: p, n: 1, }).n == 1)", "p", "h: p"),
        ("-((Box2 { h: p, n: 1, }).n) == -1", "p", "h: p"),
        ("seen(n: (Box2 { h: p, n: 1, }).n) == 1", "p", "h: p"),
        ("k > 0 && (Box2 { h: p, n: 1, }).n == 1", "p", "h: p"),
        ("(Box2 { h: p, n: 1, }).n == 1 && k > 0", "p", "h: p"),
    ]);
}

/// An arm of a conditional value that yields an owner hands it to the value built from the
/// conditional, also when the other arm makes a fresh value and the short form (ADR-0153)
/// would release the owner there.
/// BUG-0287, REQ-OWN-0011, REQ-OWN-0017
#[test]
fn a_guard_whose_conditional_value_yields_an_owner_is_rejected() {
    every_guard_is_rejected(&[
        ("(Box2 { h: if k == 1 { p } else { q }, n: 1, }).n == 1", "p", "p"),
        ("(Box2 { h: if k == 1 { p } else { mk(n: 4) }, n: 1, }).n == 1", "p", "p"),
        ("(Box2 { h: case k { 1 => q, _ => mk(n: 4), }, n: 1, }).n == 1", "q", "q"),
        (
            "(Box2 { h: case k { 1 => { println(int: 1); p; }, _ => { q; }, }, n: 1, }).n == 1",
            "p",
            "p;",
        ),
    ]);
}

/// The statements of a block of a conditional value in the guard: a `drop`, an owner bound to
/// a new name, an owner handed to a verb, a `return` of what a verb made of it, and an owner
/// that is handed over and given back.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_that_releases_or_hands_over_in_a_block_is_rejected() {
    let block = |statements: &str| {
        format!(
            "(Box2 {{ h: if k == 1 {{ {statements} mk(n: 3) }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        )
    };
    for (statements, name, place) in [
        ("drop(p);", "p", "drop(p);"),
        ("{ drop(q); }", "q", "drop(q);"),
        ("erg t = p;", "p", "erg t = p;"),
        ("eat(h: dat q);", "q", "q"),
        ("return eat(h: dat p);", "p", "p"),
        ("erg t = p; p = t;", "p", "erg t = p;"),
        ("erg t = q.buf; q.buf = t;", "q", "erg t = q.buf;"),
        ("loop { drop(p); break; }", "p", "drop(p);"),
    ] {
        assert_eq!(
            changed_by(&block(statements)),
            (name.to_owned(), place.to_owned()),
            "{statements}"
        );
    }
}

/// An assignment in a guard to a binding held outside it, to a field or to an element of one:
/// an owner, a number and an array alike.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_that_assigns_to_what_is_held_outside_it_is_rejected() {
    let block = |statements: &str| {
        format!(
            "(Box2 {{ h: if k == 1 {{ {statements} mk(n: 3) }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        )
    };
    for (statements, name, place) in [
        ("q = mk(n: 9);", "q", "q"),
        ("j = 5;", "j", "j"),
        ("j += 5;", "j", "j"),
        ("q.id = 5;", "q", "q.id"),
        ("cells[0] = 5;", "cells", "cells[0]"),
        ("loop { j += 1; if j > 2 { break; } }", "j", "j"),
    ] {
        assert_eq!(
            changed_by(&block(statements)),
            (name.to_owned(), place.to_owned()),
            "{statements}"
        );
    }
}

/// A guard of a `case` that stands inside a guard is judged against what is held outside it:
/// the participants of the verb, and the bindings of the block around it.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_inside_a_guard_observes_what_is_held_outside_it() {
    every_guard_is_rejected(&[
        (
            "(Box2 { h: case k { 1 if (Box2 { h: p, n: 1, }).n == 1 => mk(n: 3), \
             _ => mk(n: 4), }, n: 1, }).n == 1",
            "p",
            "h: p",
        ),
        (
            "(Box2 { h: if k == 1 { erg t = mk(n: 2); case k { \
             1 if (Box2 { h: t, n: 1, }).n == 1 => mk(n: 3), _ => mk(n: 4), } } \
             else { mk(n: 4) }, n: 1, }).n == 1",
            "t",
            "h: t",
        ),
    ]);
    observes(
        "(Box2 { h: case k { 1 if (Box2 { h: mk(n: 8), n: 1, }).n == 1 => mk(n: 3), \
         _ => mk(n: 4), }, n: 1, }).n == 1",
    );
}

/// A participant held outside the guard that the guard lends with `ins` is changed by the verb
/// that borrows it, in whatever position of the guard the call stands and whatever takes the
/// loan: a verb, a role method, a verb of a type parameter or an intrinsic; the whole
/// participant, a field, an element or a number; a participant that the verb itself only
/// borrows.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_that_lends_a_participant_with_ins_is_rejected() {
    let block = |statements: &str| {
        format!(
            "(Box2 {{ h: if k == 1 {{ {statements} mk(n: 3) }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        )
    };
    let place =
        "erg x = place(arena: ins ar, value: dat Node { value: 1, }); println(int: x.value);";
    for (guard, name, at) in [
        ("(Box2 { h: mk(n: touch(h: ins q)), n: 1, }).n == 1".to_owned(), "q", "q"),
        ("(Kept { w: Wrap.Full(mk(n: touch(h: ins p))), n: 1, }).n == 1".to_owned(), "p", "p"),
        ("(Box2 { h: mk(n: seen(n: touch(h: ins q))), n: 1, }).n == 1".to_owned(), "q", "q"),
        ("(Box2 { h: mk(n: cells[touch(h: ins q) - 1]), n: 1, }).n == 1".to_owned(), "q", "q"),
        ("(Holder { buf: Buffer[touch(h: ins q)], id: 1, }).id == 1".to_owned(), "q", "q"),
        ("k > 0 && (Box2 { h: mk(n: touch(h: ins q)), n: 1, }).n == 1".to_owned(), "q", "q"),
        ("(Box2 { h: mk(n: bump(self: ins q)), n: 1, }).n == 1".to_owned(), "q", "q"),
        ("(Box2 { h: mk(n: through(t: ins p)), n: 1, }).n == 1".to_owned(), "p", "p"),
        ("(Box2 { h: mk(n: fill(b: ins q.buf)), n: 1, }).n == 1".to_owned(), "q", "q.buf"),
        (
            "(Box2 { h: mk(n: raise(n: ins cells[0])), n: 1, }).n == 1".to_owned(),
            "cells",
            "cells[0]",
        ),
        ("(Box2 { h: mk(n: raise(n: ins j)), n: 1, }).n == 1".to_owned(), "j", "j"),
        ("(Box2 { h: mk(n: touch(h: ins r)), n: 1, }).n == 1".to_owned(), "r", "r"),
        (
            "(Box2 { h: mk(n: if k == 1 { touch(h: ins q) } else { 2 }), n: 1, }).n == 1"
                .to_owned(),
            "q",
            "q",
        ),
        (
            "(Box2 { h: mk(n: case k { 1 => bump(self: ins q), _ => 2, }), n: 1, }).n == 1"
                .to_owned(),
            "q",
            "q",
        ),
        (block("touch(h: ins q);"), "q", "q"),
        (block("erg n = bump(self: ins p);"), "p", "p"),
        (block("loop { touch(h: ins q); break; }"), "q", "q"),
        (block("erg t = mk(n: 2); touch(h: ins t); touch(h: ins q);"), "q", "q"),
        (block("append(handle: ins q.buf, byte: 1u8);"), "q", "q.buf"),
        (block(place), "ar", "ar"),
    ] {
        assert_eq!(
            fault_in(&lending_program(&guard)),
            (GuardAction::Lends, name.to_owned(), at.to_owned()),
            "{guard}"
        );
    }
}

/// What the guard made itself may be lent with `ins` inside the guard: a holder, a field of
/// it, a number, an element, a buffer and an arena that a block of the guard declares. Every
/// participant of the verb is still held behind the guard.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_may_lend_what_it_made_itself() {
    let local =
        "erg lr = Arena[64](); erg x = place(arena: ins lr, value: dat Node { value: 1, });";
    for (statements, value) in [
        ("erg t = mk(n: 2); touch(h: ins t);", "t"),
        ("erg t = mk(n: 2); erg n = bump(self: ins t);", "mk(n: n)"),
        ("erg t = mk(n: 2); through(t: ins t);", "t"),
        ("erg t = mk(n: 2); fill(b: ins t.buf);", "t"),
        ("erg n = 1; raise(n: ins n);", "mk(n: n)"),
        ("erg own: Array[Int, 2] = Array[Int, 2](); raise(n: ins own[0]);", "mk(n: own[0])"),
        ("erg b = Buffer[4]; append(handle: ins b, byte: 1u8);", "mk(n: 3)"),
        (local, "mk(n: x.value)"),
    ] {
        let guard = format!(
            "(Box2 {{ h: if k == 1 {{ {statements} {value} }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        );
        let source = lending_program(&guard);
        let analysis = analysis(&source).unwrap_or_else(|error| panic!("{guard}: {error:?}"));
        for name in ["p", "q", "r", "cells", "ar"] {
            let bindings = &analysis.model().bindings;
            let binding = bindings.iter().find(|binding| binding.name == name).expect(name);
            assert_eq!(binding.ownership, OwnershipState::Active, "{name} after {guard}");
        }
    }
}

/// The error says what the guard does to which participant: it hands it over, releases it,
/// assigns to it or lends it with `ins`.
/// BUG-0287, REQ-OWN-0011
#[test]
fn the_rejection_says_what_the_guard_does_to_the_participant() {
    let block = |statements: &str| {
        format!(
            "(Box2 {{ h: if k == 1 {{ {statements} mk(n: 3) }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        )
    };
    for (guard, action, does) in [
        ("(Box2 { h: p, n: 1, }).n == 1".to_owned(), GuardAction::HandsOver, "hands over `p`"),
        (block("erg t = q;"), GuardAction::HandsOver, "hands over `q`"),
        (block("return eat(h: dat p);"), GuardAction::HandsOver, "hands over `p`"),
        (block("drop(p);"), GuardAction::Releases, "releases `p`"),
        (block("q = mk(n: 9);"), GuardAction::AssignsTo, "assigns to `q`"),
        (block("q.id = 5;"), GuardAction::AssignsTo, "assigns to `q`"),
        (block("j += 5;"), GuardAction::AssignsTo, "assigns to `j`"),
        (block("cells[0] = 5;"), GuardAction::AssignsTo, "assigns to `cells`"),
        (block("touch(h: ins q);"), GuardAction::Lends, "lends `q` with `ins`"),
        (block("raise(n: ins j);"), GuardAction::Lends, "lends `j` with `ins`"),
    ] {
        let source = lending_program(&guard);
        assert_eq!(fault_in(&source).0, action, "{guard}");
        let error = analysis(&source).expect_err("rejected above");
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(
            diagnostic.message(),
            format!(
                "this guard {does}, which is held outside it; a guard only observes: do it \
                 before the `case` or in the arm"
            ),
            "{guard}"
        );
    }
}

/// A form that is rejected where it is written as the guard or as an operand of its operators
/// keeps the general wording, which names the verb: a call with a `dat` or an `ins` parameter.
/// BUG-0287, REQ-OWN-0011, REQ-VIEW-0008
#[test]
fn a_form_rejected_as_an_operand_of_the_guard_keeps_its_wording() {
    for (guard, verb) in [("eat(h: dat p) == 1", "eat"), ("touch(h: ins q) == 1", "touch")] {
        let error = analysis(&lending_program(guard)).expect_err(guard);
        assert!(
            matches!(&error.kind, SemanticErrorKind::InvalidGuardAccess { name } if name == verb),
            "{guard}: {error:?}"
        );
        let diagnostic = actus::diagnostics::semantic_diagnostic(&error);
        assert_eq!(diagnostic.code(), "E1062");
        assert_eq!(
            diagnostic.message(),
            format!(
                "case guard `{verb}` must be read-only: a guard may read bindings, call verbs that \
                 take each participant held outside it with `abs`, and hand over what it makes \
                 itself, a number or a `Bool`; bind anything else before the `case`"
            )
        );
    }
}

/// A guard that reads, observes with `abs` and constructs values from fresh values and numbers
/// stays accepted in the same positions, and every participant is still held behind it.
/// BUG-0287, REQ-OWN-0011, REQ-OWN-0012, REQ-VIEW-0008
#[test]
fn a_guard_that_only_observes_is_accepted() {
    for guard in [
        "j == 1",
        "p.id == 41 && q.id == 7",
        "hid(h: abs p) == 41",
        "(p.id as i64) == 41i64",
        "(Box2 { h: mk(n: 3), n: 1, }).n == 1",
        "(Box2 { h: mk(n: p.id), n: 1, }).n == 1",
        "(Box2 { h: mk(n: hid(h: abs p)), n: 1, }).n == 1",
        "(Box2 { h: mk(n: cells[0]), n: 1, }).n == 1",
        "(Kept { w: Wrap.Full(mk(n: 3)), n: 1, }).n == 1",
        "(Holder { buf: Buffer[j], id: 1, }).id == 1",
        "mk(n: 5).id == 5",
        "same(h: dat mk(n: 5)).id == 5",
        "(Box2 { h: mk(n: eat(h: dat mk(n: 6))), n: 1, }).n == 1",
        "(Box2 { h: if k == 1 { mk(n: 3) } else { mk(n: 4) }, n: 1, }).n == 1",
        "(Box2 { h: case k { 1 => mk(n: 3), _ => mk(n: 4), }, n: 1, }).n == 1",
        "(Box2 { h: if hid(h: abs p) == 41 { mk(n: 3) } else { mk(n: 4) }, n: 1, }).n == 1",
        "(Box2 { h: if k == 1 { abs v = ref q; mk(n: v.id) } else { mk(n: 4) }, n: 1, }).n == 1",
    ] {
        observes(guard);
    }
}

/// What the guard makes is its own: a binding of a block of the guard can be released, handed
/// over, bound to a new name and assigned to there.
/// BUG-0287, REQ-OWN-0011
#[test]
fn a_guard_may_end_and_change_what_it_made_itself() {
    let block = |statements: &str, value: &str| {
        format!(
            "(Box2 {{ h: if k == 1 {{ {statements} {value} }} else {{ mk(n: 4) }}, n: 1, }}).n == 1"
        )
    };
    for (statements, value) in [
        ("erg t = mk(n: 2); drop(t);", "mk(n: 3)"),
        ("erg t = mk(n: 2); erg u = t;", "u"),
        ("erg t = mk(n: 2); eat(h: dat t);", "mk(n: 3)"),
        ("erg t = mk(n: 2); t = mk(n: 5);", "t"),
        ("erg t = mk(n: 2); t.id = 4;", "t"),
        ("erg n = 1; n = 2; n += 1;", "mk(n: n)"),
        ("erg t = 0; loop { t += 1; if t > 2 { break; } }", "mk(n: t)"),
        ("erg own: Array[Int, 2] = Array[Int, 2](); own[0] = 4;", "mk(n: own[0])"),
    ] {
        observes(&block(statements, value));
    }
}

/// What a verb `f` with the guard `guard` is rejected for: the message and the text at the error.
fn silence_of(guard: &str) -> (String, String) {
    let source = answering(guard);
    let error = analysis(&source).err().unwrap_or_else(|| panic!("accepted: {source}"));
    let shown = actus::diagnostics::semantic_diagnostic(&error);
    assert_eq!(shown.code(), "E1062", "{source}: {error:?}");
    (shown.message().to_owned(), source[error.span.start..error.span.end].to_owned())
}

fn answering(guard: &str) -> String {
    format!(
        "struct P {{ value: Bool, }} verb f(erg b: Bool, erg n: Int) -> Bool {{ \
         return case n {{ 3 if {guard} => true, _ => false, }}; }} verb main() {{}}"
    )
}

/// GitHub issue #331.
/// REQ-OWN-0126
#[test]
fn a_guard_that_leaves_on_every_path_never_answers() {
    let choice = "if b { return true; } else { return false; }";
    let nested = format!("if b {{ {choice} }} else {{ return false; }}");
    let arms = "case b { true => { return true; }, false => { return false; }, }";
    let said = |construct: &str| {
        format!(
            "this guard leaves on every path of this `{construct}` and never answers with a `Bool`"
        )
    };
    for (guard, construct, part) in [
        (format!("copy(value: abs ({choice}))"), "if", choice),
        (format!("copy(value: abs ({nested}))"), "if", nested.as_str()),
        (format!("copy(value: abs ({arms}))"), "case", arms),
        (format!("P {{ value: {choice}, }}.value"), "if", choice),
    ] {
        assert_eq!(silence_of(&guard), (said(construct), part.to_owned()), "{guard}");
    }
}

/// GitHub issue #331: a guard answers on the paths that do not leave.
/// REQ-OWN-0126
#[test]
fn a_guard_that_leaves_on_some_paths_answers_on_the_others() {
    for guard in [
        "P { value: if b { return false; } else { true }, }.value",
        "P { value: if b { true } else { false }, }.value",
        "b && P { value: case n { 3 => true, _ => { return false; }, }, }.value",
    ] {
        analysis(&answering(guard)).unwrap_or_else(|error| panic!("{guard}: {error:?}"));
    }
}
