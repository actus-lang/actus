//! A role method and a verb of one name: whether a call gives a value is the answer of the callee
//! that the call takes (ADR-0152).
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// `tell` of the role gives a number, `tell` of the module gives nothing.
const TELLERS: &str = r#"
struct Cell { n: Int, }
struct Note { n: Int, }
role Teller { verb tell(abs self: Self) -> Int; }
perform Teller for Cell { verb tell(abs self: Cell) -> Int { return self.n; } }
verb tell(abs self: Note) { println(int: self.n); }
"#;

fn assert_tells(label: &str, body: &str) {
    let source =
        format!("{TELLERS}verb main() -> Int {{ erg a = Cell {{ n: 4, }}; {body} return 0; }}\n");
    assert_prints(label, &source, "4");
}

/// REQ-OWN-0134
#[test]
fn the_method_that_a_call_takes_gives_the_value() {
    assert_tells("assignment", "erg x = 1; x = tell(self: abs a); println(int: x);");
    assert_tells(
        "element",
        "erg x = Array[Int, 2](); x[0] = tell(self: abs a); println(int: x[0]);",
    );
    assert_tells("arm", "erg x = if a.n > 2 { tell(self: abs a) } else { 3 }; println(int: x);");
}
