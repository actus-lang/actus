//! A call hands each argument to the parameter its label names, whatever order
//! the call writes them in, and evaluates them in the order they are written
//! (REQ-CG-0037). Each program runs on every back end that is built in.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const VERBS: &str = r#"
struct P { erg b: Buffer, n: Int, }
role Mix { verb mix(abs self: Self, erg k: Int, erg l: Int) -> Int; }
perform Mix for P { verb mix(abs self: P, erg k: Int, erg l: Int) -> Int { return self.n * 100 + k * 10 + l; } }
verb say(erg n: Int) -> Int { println(int: n); return n; }
verb digits(erg a: Int, erg b: Int, erg d: Int) -> Int { return a * 10000 + b * 100 + d; }
verb lend(ins a: Int, abs p: P, erg n: Int) -> Int { a += p.n; return a * 100 + n; }
verb given[T](erg n: Int, abs x: T) -> Int { return n * 10; }
verb pair[T](abs left: T, abs right: T, erg k: Int) -> Int { return k + 0; }
verb moved(dat p: P, abs q: P) -> Int { return p.n * 10 + q.n; }
verb through(abs m: dynamic Mix) -> Int { return mix(self: abs m, l: say(n: 1), k: say(n: 2)); }
"#;

/// REQ-CG-0037
#[test]
fn each_argument_goes_to_the_parameter_that_its_label_names() {
    for (label, body, expected) in [
        (
            "scalars",
            "println(int: digits(b: say(n: 1), a: say(n: 2), d: say(n: 3)));",
            "1 2 3 20103",
        ),
        ("rotated", "println(int: digits(d: 4, b: 5, a: 6));", "60504"),
        (
            "roles",
            "erg p = P { b: Buffer[2], n: 5, }; erg c = 3; println(int: lend(n: 7, p: abs p, a: ins c)); println(int: c);",
            "807 8",
        ),
        (
            "owners",
            "erg p = P { b: Buffer[2], n: 5, }; erg q = P { b: Buffer[2], n: 6, }; println(int: moved(q: abs q, p: dat p));",
            "56",
        ),
        (
            "method",
            "erg p = P { b: Buffer[2], n: 5, }; println(int: mix(self: abs p, l: say(n: 1), k: say(n: 2)));",
            "1 2 521",
        ),
        (
            "dynamic",
            "erg p = P { b: Buffer[2], n: 5, }; println(int: through(m: abs p));",
            "1 2 521",
        ),
        (
            "generic",
            "erg x = 1; erg y = 2; println(int: pair(k: 9, right: abs x, left: abs y));",
            "9",
        ),
        (
            "inferred",
            "erg p = P { b: Buffer[2], n: 5, }; println(int: given(x: abs p, n: 4));",
            "40",
        ),
        (
            "intrinsic",
            "erg b = Buffer[2]; b[0] = 65; append(byte: 66, handle: ins b); println(int: buffer_length(buffer: abs b));",
            "3",
        ),
    ] {
        let source = format!("{VERBS}\nverb main() -> Int {{ {body} return 0; }}\n");
        assert_prints(&format!("labels-{label}"), &source, expected);
    }
}
