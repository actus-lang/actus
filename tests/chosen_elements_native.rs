//! What a call observes in a value that nobody holds ends once, after the call: the value that a
//! conditional chooses (REQ-OWN-0139 in ADR-0133), and a new buffer (REQ-OWN-0140 in ADR-0129). The
//! programs run under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const DECLARED: &str = "enum Fault { Bad, }
struct Row { erg b: Buffer, n: Int, }
perform Drop for Row { verb drop(ins self: Row) { println(int: 0 - self.n); } }
verb row(erg n: Int) -> Row { erg b = Buffer[n]; b[0] = 7; return Row { b: b, n: n, }; }
verb rows(erg n: Int) -> Array[Option[Row], 2] { erg a = Array[Option[Row], 2]();
a[0] = Option[Row].Some(row(n: n)); a[1] = Option[Row].Some(row(n: n + 1)); return a; }
verb bytes(erg n: Int) -> Buffer { return Buffer[n]; }
verb ask(erg n: Int) -> Result[Int, Fault] { if n > 5 { return Err(Fault.Bad); } return Ok(n); }
verb look(abs r: Option[Row]) -> Int {
println(int: 50); return case r { Option.Some(x) => 100 + x.n, Option.None => 0, }; }
";

/// Runs `body` with `k` 1 and 3; `go` ends with 201 and 203, or with 400 when `body` leaves it.
fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{DECLARED}verb go(erg k: Int) -> Result[Int, Fault] {{ {body} return Ok(200 + k); }}
verb told(abs r: Result[Int, Fault]) -> Int {{
return case r {{ Result.Ok(v) => v, Result.Err(_) => 400, }}; }}
verb main() {{ erg a = go(k: 1); println(int: told(r: abs a));
erg b = go(k: 3); println(int: told(r: abs b)); }}\n"
    );
    assert_prints(label, &source, expected);
}

/// REQ-OWN-0139
/// GitHub issue #420
#[test]
fn the_value_that_is_chosen_ends_once_after_the_call() {
    for (label, chosen) in [
        ("if", "if k > 2 { rows(n: 1) } else { rows(n: 3) }"),
        ("case", "case k { 3 => rows(n: 1), _ => { erg w = rows(n: 3); w; }, }"),
        ("nested", "if k > 2 { if k > 7 { rows(n: 8) } else { rows(n: 1) } } else { rows(n: 3) }"),
    ] {
        let body = format!("println(int: look(r: abs ({chosen})[1]));");
        assert_runs(label, &body, "50 104 -4 -3 201 50 102 -2 -1 203");
        let body = format!(
            "println(int: look(r: abs ({chosen})[if k > 2 {{ return Ok(230); }} else {{ 0 }}]));"
        );
        assert_runs(&format!("{label}-index"), &body, "50 103 -4 -3 201 -2 -1 230");
    }
    assert_runs(
        "owners",
        "erg p = rows(n: 1); erg q = rows(n: 3); \
         println(int: look(r: abs (if k > 2 { p } else { q })[1])); println(int: 6);",
        "50 104 6 -4 -3 -2 -1 201 50 102 6 -4 -3 -2 -1 203",
    );
}

/// REQ-OWN-0140
/// GitHub issue #421
#[test]
fn a_new_buffer_ends_once_after_the_action_on_it() {
    for (label, buffer, end) in [
        ("literal", "Buffer[3]", ""),
        ("made", "bytes(n: 3)", ""),
        ("part", "row(n: 3).b", "-3 "),
        ("borrowed", "ref row(n: 3).b", "-3 "),
    ] {
        let length = format!("println(int: buffer_length(buffer: abs {buffer}));");
        assert_runs(&format!("{label}-length"), &length, &format!("{end}3 201 {end}3 203"));
        let twice = format!(
            "erg n = buffer_length(buffer: abs {buffer}) + buffer_length(buffer: abs {buffer}); \
             println(int: n);"
        );
        assert_runs(&format!("{label}-twice"), &twice, &format!("{end}{end}6 201 {end}{end}6 203"));
        let checksum = format!(
            "println(int: if crc32(buffer: abs {buffer}, start: 0, end: buffer_length(buffer: abs {buffer})) == 0 \
             {{ 1 }} else {{ 0 }});"
        );
        assert_runs(
            &format!("{label}-checksum"),
            &checksum,
            &format!("{end}{end}0 201 {end}{end}0 203"),
        );
    }
}
