//! What a call takes when it acts, and what it reads before.

use super::tests::bodies_named;

const PARTICIPANTS: &str = r#"
struct Page { number: Int }
enum Mode { Slow, Fast }
verb renew(ins page: Page) -> Int { page.number = 7; return 1; }
verb turn(ins mode: Mode) -> Int { mode = Mode.Fast; return 1; }
verb see(abs page: Page, erg by: Int) -> Int { return page.number + by; }
verb keep(dat page: Page, erg by: Int) -> Int { return page.number + by; }
verb look(abs mode: Mode, erg by: Int) -> Int { return by; }
verb store(dat mode: Mode, erg by: Int) -> Int { return by; }
"#;

fn assert_body(name: &str, source: &str, expected: &str) {
    let source = format!("{PARTICIPANTS}{source}");
    assert_eq!(bodies_named(&[name], &source), expected.trim_start());
}

/// REQ-CG-0106
#[test]
fn a_call_observes_what_a_later_argument_left() {
    let source = "verb run(ins page: Page) -> Int { \
return see(page: abs page, by: renew(page: ins page)); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter page, ins <root>::Page
    _2: temporary, Int
block 0:
    storage _2
    _2 = call <root>::renew(ins lend _1), go to block 1
block 1:
    _0 = call <root>::see(abs observe _1, _2), go to block 2
block 2:
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0106
#[test]
fn a_call_is_handed_what_a_later_argument_left() {
    let source = "verb run(dat page: Page) -> Int { \
return keep(page: dat page, by: renew(page: ins page)); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter page, dat <root>::Page
    _2: temporary, Int
block 0:
    storage _2
    _2 = call <root>::renew(ins lend _1), go to block 1
block 1:
    _0 = call <root>::keep(dat hand over _1, _2), go to block 2
block 2:
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0116
#[test]
fn an_enum_without_a_payload_is_read_before_a_later_argument_changes_it() {
    let source = "verb run(ins mode: Mode) -> Int { \
return look(mode: abs mode, by: turn(mode: ins mode)); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter mode, ins <root>::Mode
    _2: temporary, <root>::Mode
    _3: temporary, Int
block 0:
    storage _2
    _2 = _1
    storage _3
    _3 = call <root>::turn(ins lend _1), go to block 1
block 1:
    _0 = call <root>::look(abs observe _2, _3), go to block 2
block 2:
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0116
///
/// The call gets what was read, and the participant itself leaves when the call acts.
#[test]
fn an_enum_without_a_payload_leaves_when_the_call_acts() {
    let source = "verb run(dat mode: Mode) -> Int { \
return store(mode: dat mode, by: turn(mode: ins mode)); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter mode, dat <root>::Mode
    _2: temporary, <root>::Mode
    _3: temporary, Int
    _4: temporary, erg <root>::Mode
block 0:
    storage _2
    _2 = _1
    storage _3
    _3 = call <root>::turn(ins lend _1), go to block 1
block 1:
    storage _4
    _4 = hand over _1
    _0 = call <root>::store(dat hand over _2, _3), go to block 2
block 2:
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0116
#[test]
fn a_comparison_reads_an_enum_before_its_other_side_changes_it() {
    let source = "verb turned(ins mode: Mode) -> Mode { mode = Mode.Fast; return Mode.Slow; }
verb run(ins mode: Mode) -> Bool { return mode == turned(mode: ins mode); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Bool
    _1: parameter mode, ins <root>::Mode
    _2: temporary, <root>::Mode
    _3: temporary, erg <root>::Mode
block 0:
    storage _2
    _2 = _1
    storage _3
    _3 = call <root>::turned(ins lend _1), go to block 1
block 1:
    _0 = observe _2 == observe _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0116
///
/// The analysis makes the read of the left side a step of its own before the `?`.
#[test]
fn a_comparison_that_may_leave_hands_nothing_over() {
    let source = "verb other() -> Result[Mode, Int] { return Ok(Mode.Slow); }
verb run(dat mode: Mode) -> Result[Mode, Int] { \
if mode == other()? { return Err(1); } return Ok(mode); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, erg Result[<root>::Mode, Int]
    _1: parameter mode, dat <root>::Mode
    _2: temporary, <root>::Mode
    _3: temporary, erg <root>::Mode
    _4: temporary, erg Result[<root>::Mode, Int]
    _5: temporary, Bool
block 0:
    storage _2
    _2 = _1
    storage _3
    storage _4
    _4 = call <root>::other(), go to block 1
block 1:
    case _4, variant 0 go to block 2, variant 1 go to block 3    # of `?`
block 2:
    _3 = hand over _4.(variant 0, slot 0)
    no storage _4    # of the end of a scope
    storage _5
    _5 = observe _2 == observe _3
    if _5 go to block 4, otherwise block 5    # of a choice
block 3:
    _0 = Result[<root>::Mode, Int] variant 1(0: _4.(variant 1, slot 0))    # of `?`
    no storage _4    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return    # of `?`
block 4:
    _0 = Result[<root>::Mode, Int] variant 1(0: 1: Int)
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
block 5:
    no storage _5    # of the end of a scope
    _0 = Result[<root>::Mode, Int] variant 0(0: hand over _1)
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0106
///
/// An arm that binds the participant takes it over, though it writes no role.
#[test]
fn a_value_is_read_before_an_arm_takes_its_participant_over() {
    let source = "verb run(dat page: Page) -> Int { \
return page.number + if page.number > 1 { erg taken = page; taken.number } else { 2 }; }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter page, dat <root>::Page
    _2: temporary, Int
    _3: temporary, Int
    _4: temporary, Bool
    _5: binding taken, erg <root>::Page
block 0:
    storage _2
    _2 = _1.number
    storage _3
    storage _4
    _4 = _1.number > 1: Int
    if _4 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _5
    _5 = hand over _1
    _3 = _5.number
    no storage _5    # of the end of a scope
    go to block 3    # of a choice
block 2:
    end _1
    _3 = 2: Int
    go to block 3    # of a choice
block 3:
    no storage _4    # of the end of a scope
    _0 = _2 + _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0106
///
/// A field takes the participant over where it is written, without a role.
#[test]
fn a_value_is_read_before_a_field_takes_its_participant_over() {
    let source = "struct Held { erg page: Page }
verb close(dat held: Held) -> Int { return held.page.number; }
verb run(dat page: Page) -> Int { return page.number + close(held: dat Held { page: page }); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter page, dat <root>::Page
    _2: temporary, Int
    _3: temporary, Int
    _4: temporary, erg <root>::Held
block 0:
    storage _2
    _2 = _1.number
    storage _3
    storage _4
    _4 = <root>::Held { page: hand over _1 }
    _3 = call <root>::close(dat hand over _4), go to block 1
block 1:
    no storage _4    # of the end of a scope
    _0 = _2 + _3
    no storage _3    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// REQ-CG-0108
///
/// Nothing takes the value of the choice: what is only lent to the verb stays with its owner.
#[test]
fn an_arm_that_nothing_takes_leaves_what_is_lent_where_it_is() {
    let source = "verb run(ins page: Page, erg first: Bool) { \
(if first { page } else { Page { number: 2 } }); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: parameter page, ins <root>::Page
    _1: parameter first, Bool
    _2: temporary, abs <root>::Page
    _3: temporary, erg <root>::Page
block 0:
    if _1 go to block 1, otherwise block 2    # of a choice
block 1:
    storage _2
    _2 = observe _0
    no storage _2    # of the end of a scope
    go to block 3    # of a choice
block 2:
    storage _3
    _3 = <root>::Page { number: 2: Int }
    no storage _3    # of the end of a scope
    go to block 3    # of a choice
block 3:
    return    # of the end of a scope
"#,
    );
}

/// The value of an enum with a drop contract is released once, so it is not read: the call is
/// handed what the later argument left.
/// REQ-CG-0116
#[test]
fn an_enum_with_a_drop_contract_waits_for_the_call() {
    let source = "perform Drop for Mode { verb drop(ins self: Mode) { println(int: 1); } }
verb run(dat mode: Mode) -> Int { return store(mode: dat mode, by: turn(mode: ins mode)); }";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter mode, dat <root>::Mode
    _2: temporary, Int
block 0:
    storage _2
    _2 = call <root>::turn(ins lend _1), go to block 1
block 1:
    _0 = call <root>::store(dat hand over _1, _2), go to block 2
block 2:
    no storage _2    # of the end of a scope
    return
"#,
    );
}

/// An arena that takes another one leaves nothing of what lies in it, so a part of it is read
/// before.
/// REQ-CG-0106
#[test]
fn what_an_arena_has_is_read_before_the_arena_changes() {
    let source = "verb run(erg again: Bool) -> Int {
    erg arena = Arena[64]();
    erg page = place(arena: ins arena, value: Page { number: 7 });
    return page.number + if again { arena = Arena[64](); 1 } else { 2 };
}";
    assert_body(
        "run",
        source,
        r#"
body run
    _0: result, Int
    _1: parameter again, Bool
    _2: binding arena, erg Arena[64]
    _3: binding page, erg <root>::Page
    _4: temporary, erg <root>::Page
    _5: temporary, Int
    _6: temporary, Int
block 0:
    storage _2
    _2 = call make arena(), go to block 1
block 1:
    storage _3
    storage _4
    _4 = <root>::Page { number: 7: Int }
    _3 = call place(ins lend _2, dat hand over _4), go to block 2
block 2:
    no storage _4    # of the end of a scope
    storage _5
    _5 = _3.number
    storage _6
    if _1 go to block 3, otherwise block 4    # of a choice
block 3:
    call empty arena(ins lend _2), go to block 5
block 4:
    _6 = 2: Int
    go to block 6    # of a choice
block 5:
    _6 = 1: Int
    go to block 6    # of a choice
block 6:
    _0 = _5 + _6
    no storage _6    # of the end of a scope
    no storage _5    # of the end of a scope
    no storage _3    # of the end of a scope
    end _2    # of the end of a scope
    no storage _2    # of the end of a scope
    return
"#,
    );
}
