//! What becomes of a box that an arm of an `if` or a `case` makes and that an
//! `abs` binding observes as its contents (ADR-0146, ADR-0147). Every program
//! runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "boxed/support.rs"]
mod support;

use support::{assert_project_runs, check_errors};

/// A `Tok` prints its negated number when it is released, and `mk` boxes one.
const TOK: &str = r#"import { open std::boxed, };
struct Tok { id: Int, erg room: Buffer, }
perform Drop for Tok { verb drop(ins self: Tok) { println(int: 0 - self.id); } }
meta effect("allocation")
verb mk(erg id: Int) -> Result[Boxed[Tok], BoxedError] {
    return box(value: dat Tok { id: id, room: Buffer[2], });
}
verb seen(abs tok: Tok) -> Int { return tok.id; }
"#;

/// A program whose verb `run` does `body` once for each `k` of `turns`.
fn assert_runs(label: &str, body: &str, turns: &[u8], expected: &str) {
    let calls: String = turns.iter().map(|k| format!("    drop(run(k: {k}));\n")).collect();
    let main = format!(
        "{TOK}meta effect(\"allocation\")\nverb run(erg k: Int) -> Result[Int, BoxedError] {{\n\
         {body}\n    return Ok(0);\n}}\nmeta effect(\"allocation\")\n\
         verb main() -> Int {{\n{calls}    return 0;\n}}\n"
    );
    assert_project_runs(label, &[("src/main.act", &main)], expected);
}

/// A box that every arm makes, or declares, is released once where the binding ends that observes
/// its contents, in either spelling of the choice.
///
/// GitHub issue #293.
/// REQ-CLEAN-0082, REQ-CLEAN-0097, REQ-STD-0020
#[test]
fn a_box_that_the_arms_make_ends_with_its_view() {
    let body = r#"
    { abs v: Tok = ref if k == 0 { mk(id: 1)? } else { mk(id: 2)? }; println(int: v.id + seen(tok: abs v)); }
    { abs v: Tok = ref case k { 0 => mk(id: 3)?, _ => { erg made = mk(id: 4)?; made; }, }; println(int: v.id); }
    { abs v = ref if k == 0 { mk(id: 5)? } else { mk(id: 6)? }; println(int: v.id); }"#;
    assert_runs("made", body, &[0, 1], "2 -1 3 -3 5 -5 4 -2 4 -4 6 -6");
}

/// The box ends at every exit that leaves the scope of the view, and in every turn of a loop.
///
/// GitHub issue #293.
/// REQ-CLEAN-0082, REQ-STD-0020
#[test]
fn a_box_that_the_arms_make_ends_at_every_exit() {
    let body = r#"
    for erg turn in 0..4 {
        abs v: Tok = ref case turn { 0 => mk(id: 10)?, 1 => { erg made = mk(id: 11)?; made; }, _ => mk(id: 12)?, };
        if turn == k { continue; } else { println(int: v.id); };
        if turn == 1 { break; } else { println(int: 100); };
    }
    abs w: Tok = ref if k == 0 { mk(id: 20)? } else if k == 1 { return Ok(1); } else { mk(id: 21)? };
    if k == 0 { println(int: seen(tok: abs w)); return Ok(2); } else { println(int: 200); };"#;
    let expected =
        "-10 11 -11 20 -20 10 100 -10 -11 12 100 -12 12 100 -12 10 100 -10 11 -11 200 -21";
    assert_runs("exits", body, &[0, 1, 2], expected);
}

/// An owner that an arm declares and that a conditional inside the arm names ends with the view,
/// like one that the innermost arm declares.
///
/// GitHub issue #293.
/// REQ-CLEAN-0097, REQ-STD-0020
#[test]
fn an_owner_of_an_outer_arm_that_a_nested_choice_names_ends_with_the_view() {
    let body = r#"
    { abs v: Tok = ref case k { 0 => { erg a = mk(id: 1)?; (if k == 0 { a } else { mk(id: 2)? }); }, _ => mk(id: 3)?, }; println(int: v.id); }
    { abs v = ref case k { 0 => { erg a = Tok { id: 4, room: Buffer[1], }; case k { 0 => a, _ => Tok { id: 5, room: Buffer[1], }, }; }, _ => Tok { id: 6, room: Buffer[1], }, }; println(int: v.id); }"#;
    assert_runs("nested", body, &[0, 1], "1 -1 4 -4 3 -3 6 -6");
}

/// A choice between a box that an arm makes and one that an arm names has no one state to be
/// released in, in either spelling.
///
/// GitHub issue #293.
/// REQ-VIEW-0094, REQ-CLEAN-0082, REQ-STD-0020
#[test]
fn an_arm_that_makes_a_box_beside_one_that_names_a_box_is_rejected() {
    for value in [
        "if k == 0 { held } else { mk(id: 2)? }",
        "case k { 0 => { erg made = mk(id: 2)?; made; }, _ => held, }",
    ] {
        let main = format!(
            "{TOK}meta effect(\"allocation\")\nverb run(erg k: Int) -> Result[Int, BoxedError] {{\n\
             erg held = mk(id: 1)?;\nabs v: Tok = ref {value};\nreturn Ok(v.id);\n}}\n\
             meta effect(\"allocation\")\nverb main() -> Int {{ drop(run(k: 0)); return 0; }}\n"
        );
        let errors = check_errors("mixed", &[("src/main.act", &main)]);
        assert!(errors.contains("error[E1061]"), "{value}: {errors}");
    }
}

/// An `abs` field or payload has no scope that could hold a box that an arm makes. The block of
/// the box is such an owner also when its contents hold no resource.
///
/// GitHub issue #293.
/// REQ-VIEW-0098, REQ-STD-0020
#[test]
fn a_field_or_payload_that_observes_a_box_that_an_arm_makes_is_rejected() {
    let choice =
        "ref if k == 0 { erg one = always(id: 1); one } else { erg two = always(id: 2); two }";
    for held in [format!("Keep {{ plain: {choice}, count: 1, }}"), format!("Seen.One({choice})")] {
        let main = format!(
            r#"import {{ open std::boxed, }};
struct Plain {{ id: Int, }}
struct Keep {{ abs plain: Plain, count: Int, }}
enum Seen {{ One(abs Plain), None, }}
meta effect("allocation")
verb always(erg id: Int) -> Boxed[Plain] {{
    loop {{
        erg boxed = box(value: dat Plain {{ id: id, }});
        case dat boxed {{ Result.Ok(plain) => {{ return plain; }}, Result.Err(_) => {{ }}, }};
    }}
}}
meta effect("allocation")
verb main() -> Int {{ erg k = 0; erg keep = {held}; drop(keep); return 0; }}
"#
        );
        let errors = check_errors("held", &[("src/main.act", &main)]);
        assert!(errors.contains("error[E1160]"), "{held}: {errors}");
    }
}
