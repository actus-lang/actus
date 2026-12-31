//! Values that no binding owns end where the program last reads them, whatever
//! their size: a literal, a constructor or a call that a statement or an arm
//! discards, a value that a field or an element is read from, and a value that
//! an `abs` binding keeps (ADR-0125, ADR-0146). A value of 64 KiB or more has
//! a heap block of its own, so each of them is a leak under valgrind when it
//! does not end.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

const DECLARATIONS: &str = "
struct L { pad: Array[u8, 70000], n: Int, }
struct H { l: L, m: Int, }
struct Own { pad: Array[u8, 70000], erg b: Buffer, n: Int, }
struct Home { erg part: Own, n: Int, }
struct Small { erg b: Buffer, n: Int, }
enum E { A(Small), B, }
verb mk(erg n: Int) -> L { return L { pad: Array[u8, 70000](), n: n, }; }
verb mh(erg n: Int) -> H { return H { l: mk(n: n), m: n, }; }
verb own(erg n: Int) -> Own { return Own { pad: Array[u8, 70000](), b: Buffer[n], n: n, }; }
verb small(erg n: Int) -> Small { return Small { b: Buffer[n], n: n, }; }
verb see(abs x: L) -> Int { return x.n; }
verb see_own(abs x: Own) -> Int { return buffer_length(buffer: abs x.b) + x.n; }
verb keep(erg x: L) -> Int { x.n += 1; return x.n; }
verb keep_own(erg x: Own) -> Int { return x.n; }
";

/// Runs `body` in a loop of three turns, in which `i` is 1, 2 and 3 and
/// `s` is what it sums up.
fn assert_sums(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{DECLARATIONS}verb main() -> Int {{ erg s = 0; for erg i in 1..4 {{ {body} }} println(int: s); return 0; }}"
    );
    checked_runs::assert_prints(&format!("unheld-{label}"), &source, expected);
}

/// REQ-CLEAN-0040, REQ-CLEAN-0041
#[test]
fn a_value_that_is_discarded_ends() {
    assert_sums("literal", "L { pad: Array[u8, 70000](), n: 4, }; s += i;", "6");
    assert_sums("small-literal", "Small { b: Buffer[4], n: i, }; s += i;", "6");
    assert_sums("buffer", "Buffer[i]; s += i;", "6");
    assert_sums("constructor", "E.A(small(n: i)); s += i;", "6");
    assert_sums("array", "Array[Option[Buffer], 3](); s += i;", "6");
    assert_sums(
        "arm",
        "case i { 1 => small(n: 3), 2 => small(n: 4), _ => Small { b: Buffer[1], n: 4, }, }; s += i;",
        "6",
    );
    assert_sums("call", "mk(n: i); s += i;", "6");
}

/// GitHub issue #335: a call of an action of the language is a statement like the call of a verb.
///
/// REQ-CG-0073, REQ-CLEAN-0040
#[test]
fn an_action_of_the_language_that_nothing_receives_ends() {
    assert_sums("size", "size_of[L](); align_of[H](); s += i;", "6");
    assert_sums("arena", "Arena[70000](); s += i;", "6");
    assert_sums("dropped", "drop(Arena[64]()); drop(size_of[L]()); s += i;", "6");
    assert_sums("copied", "copy(value: abs s); s += i;", "6");
    assert_sums(
        "action-in-an-arm",
        "if i == 2 { Arena[64](); } else { size_of[L](); } s += i;",
        "6",
    );
    assert_sums(
        "action-in-a-case",
        "case i { 1 => size_of[L](), _ => align_of[L](), }; s += i;",
        "6",
    );
}

/// REQ-CLEAN-0040
#[test]
fn a_large_value_that_is_read_ends_after_the_read() {
    assert_sums("field", "s += L { pad: Array[u8, 70000](), n: i, }.n;", "6");
    assert_sums("path", "s += H { l: L { pad: Array[u8, 70000](), n: i, }, m: 2, }.l.n;", "6");
    assert_sums("sum", "s += L { pad: Array[u8, 70000](), n: i, }.n + mk(n: i).n;", "12");
    assert_sums(
        "conditional",
        "s += (if i == 1 { L { pad: Array[u8, 70000](), n: 4, } } else { mk(n: i) }).n;",
        "9",
    );
    assert_sums("element", "s += Array[L, 2]()[1].n + i;", "6");
}

/// REQ-CLEAN-0082, REQ-VIEW-0094
#[test]
fn a_large_value_that_an_abs_binding_keeps_ends_with_its_scope() {
    assert_sums("call-kept", "abs v = ref mk(n: i); s += see(x: abs v);", "6");
    assert_sums("literal-kept", "abs v = ref L { pad: Array[u8, 70000](), n: i, }; s += v.n;", "6");
    assert_sums("part-kept", "abs v = ref mh(n: i).l; s += see(x: abs v);", "6");
    assert_sums(
        "literal-part-kept",
        "abs v = ref H { l: mk(n: i), m: 2, }.l; s += see(x: abs v);",
        "6",
    );
    assert_sums(
        "chosen",
        "abs v = ref if i == 1 { mk(n: 7) } else { mh(n: i).l }; s += see(x: abs v);",
        "12",
    );
    assert_sums(
        "chosen-mixed",
        "erg o = mk(n: 9); abs w = ref o; abs v = ref case i { 1 => o, 2 => w, _ => mk(n: 3), }; \
         s += see(x: abs v) + o.n;",
        "48",
    );
}

/// REQ-CG-0043, REQ-VIEW-0109
#[test]
fn a_view_that_is_chosen_makes_no_value() {
    let owners = "erg o = Home { part: own(n: 2), n: 1, }; erg p = own(n: 3);";
    assert_sums(
        "field-or-owner",
        &format!(
            "{owners} abs v = ref if i == 1 {{ o.part }} else {{ p }}; s += see_own(x: abs v);"
        ),
        "16",
    );
    assert_sums(
        "nested",
        &format!(
            "{owners} abs v = ref if i == 1 {{ if o.n == 1 {{ o.part }} else {{ p }} }} \
             else {{ case i {{ 2 => p, _ => o.part, }} }}; s += see_own(x: abs v);"
        ),
        "14",
    );
}

/// REQ-CG-0027
#[test]
fn a_large_value_that_an_erg_parameter_takes_ends_with_the_callee() {
    assert_sums("owner", "erg o = mk(n: i); s += keep(x: erg o);", "9");
    assert_sums("made", "s += keep(x: erg mk(n: i));", "9");
    assert_sums("owning", "erg o = own(n: i); s += keep_own(x: erg o);", "6");
    assert_sums("owning-made", "s += keep_own(x: erg own(n: i));", "6");
}
