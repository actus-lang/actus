//! A `String` that a verb is lent with `ins` and gives a new value (REQ-CG-0086 in ADR-0147, GitHub
//! issue #398). Its owner holds the new value after the call, on every path to and from it.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const NAME: &str = r#"
verb name(ins text: String, abs n: Int) -> Int {
    text = case n { 0 => "zero", 1 => "one", _ => "many", };
    return n + 1;
}
"#;

fn assert_main_prints(label: &str, declarations: &str, body: &str, expected: &str) {
    let source =
        format!("{NAME}{declarations}\nverb main() -> Int {{\n{body}\n    return 0;\n}}\n");
    assert_prints(label, &source, expected);
}

/// REQ-CG-0086
#[test]
fn a_binding_and_the_loan_of_a_loan_hold_the_new_string() {
    assert_main_prints(
        "binding",
        r#"verb pass(ins text: String) { name(text: text, n: 1); println(string: abs text); }
verb exchange(ins left: String, ins right: String, dat next: String) { left = right; right = next; }"#,
        r#"    erg a: String = "a";
    name(text: ins a, n: 0);
    println(string: abs a);
    pass(text: ins a);
    erg b: String = "a longer text";
    erg next: String = "next";
    exchange(left: ins a, right: ins b, next: dat next);
    println(string: abs a);
    println(string: abs b);"#,
        "zero one a longer text next",
    );
}

/// REQ-CG-0086
#[test]
fn a_field_and_an_element_hold_the_new_string() {
    assert_main_prints(
        "places",
        r#"struct Line { n: Int, text: String, }
struct Page { n: Int, line: Line, }
verb end(ins page: Page) { name(text: ins page.line.text, n: 9); page.n += 1; }"#,
        r#"    erg page = Page { n: 3, line: Line { n: 4, text: "a", }, };
    name(text: ins page.line.text, n: 1);
    println(string: abs page.line.text);
    end(page: ins page);
    println(string: abs page.line.text);
    println(int: page.n + page.line.n);
    erg lines = Array[Line, 2]();
    for erg i in 0..2 { name(text: ins lines[i].text, n: i); }
    println(string: abs lines[0].text);
    println(string: abs lines[1].text);"#,
        "one many 8 zero one",
    );
}

/// The verb that changed the string leaves by an early `return` and by a `?`, and the caller lends
/// it in a loop, in an arm and in a condition.
/// REQ-CG-0086, REQ-CG-0010, REQ-CG-0023
#[test]
fn every_path_carries_the_new_string() {
    assert_main_prints(
        "paths",
        r#"verb whole(abs n: Int) -> Result[Int, Int] { if n == 0 { return Err(0); } return Ok(n); }
verb leave(ins text: String, abs n: Int) -> Result[Int, Int] {
    text = "before";
    erg got = whole(n: n)?;
    if got == 1 { text = "early"; return Ok(1); }
    text = "last";
    return Ok(got);
}"#,
        r#"    erg text: String = "a";
    for erg n in 0..3 {
        erg left = leave(text: ins text, n: n);
        println(int: case dat left { Result.Ok(got) => got, Result.Err(_) => 90, });
        println(string: abs text);
    }
    for erg i in 0..4 {
        if i == 1 { continue; }
        if i == 2 { name(text: ins text, n: 1); break; }
    }
    println(string: abs text);
    erg both = name(text: ins text, n: 0) == 9 && name(text: ins text, n: 5) == 6;
    println(bool: both);
    println(string: abs text);
    println(int: if both { 1 } else { name(text: ins text, n: 7) });
    println(string: abs text);"#,
        "90 before 1 early 2 last one false zero 8 many",
    );
}

/// REQ-CG-0086
#[test]
fn a_role_method_and_a_generic_verb_leave_the_new_string() {
    assert_main_prints(
        "callees",
        r#"struct Pen { n: Int, }
role Writes { verb write(abs self: Self, ins text: String); }
perform Writes for Pen { verb write(abs self: Pen, ins text: String) { name(text: ins text, n: self.n); } }
role Ends { verb end(ins self: Self); }
perform Ends for String { verb end(ins self: String) { self = "ended"; } }
verb by[P: Writes](abs pen: P, ins text: String) { write(self: abs pen, text: ins text); }
verb any(abs pen: dynamic Writes, ins text: String) { write(self: abs pen, text: ins text); }
verb put[T](ins at: T, dat value: T) { at = value; }"#,
        r#"    erg pen = Pen { n: 0, };
    erg other = Pen { n: 1, };
    erg text: String = "a";
    by(pen: abs pen, text: ins text);
    println(string: abs text);
    any(pen: abs other, text: ins text);
    println(string: abs text);
    erg value: String = "value";
    put(at: ins text, value: dat value);
    println(string: abs text);
    end(self: ins text);
    println(string: abs text);"#,
        "zero one value ended",
    );
}
