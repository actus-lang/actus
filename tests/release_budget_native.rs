//! The budget of `meta bounded` holds one call for each drop contract that the releases of a verb
//! run (REQ-EFF-0013). Each form runs on every back end, where the drop contract prints a line, and
//! the least `max_calls` that the check accepts is the number of lines.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

const TYPES: &str = "struct Holder { erg c: Cell, n: Int, }
struct Two { erg a: Cell, erg b: Cell, }
struct Nest { erg t: Two, erg c: Cell, }
enum Pair { Both(Cell, Cell), One(Cell), Empty, }
enum Loose { Both(Cell, Cell), One(Cell), Empty, }
perform Drop for Pair { CONTRACT }
";

/// The parameter of the form with its argument, the body, the drop contracts that run, and the calls
/// that the body writes itself.
type Form = (&'static str, &'static str, &'static str, usize, usize);

const FORMS: [Form; 18] = [
    ("", "", "erg c = Cell { n: 1 }; return 1;", 1, 0),
    ("", "", "erg c = Cell { n: 1 }; drop(c); return 1;", 1, 0),
    ("", "", "erg c = Cell { n: 1 }; c = Cell { n: 2 }; return 1;", 2, 0),
    ("", "", "erg h = Holder { c: Cell { n: 1 }, n: 1 }; h.c = Cell { n: 2 }; return 1;", 2, 0),
    ("", "", "return make(n: 1).n;", 1, 1),
    ("", "", "for erg i in 0..3 { erg c = Cell { n: i }; } return 1;", 3, 0),
    ("", "", "for erg i in 0..3 { erg c = Cell { n: i }; if i > 5 { break; } } return 1;", 3, 0),
    ("", "", "erg c = Cell { n: 1 }; for erg i in 0..3 { c = Cell { n: i }; } return 1;", 4, 0),
    ("", "", "erg s: Int = 0; for erg i in 0..3 { s = s + make(n: i).n; } return s;", 3, 3),
    ("erg k: Int", "k: 1", "erg c = Cell { n: 1 }; if k > 5 { return 1; } return 2;", 1, 0),
    (
        "erg k: Int",
        "k: 1",
        "if k > 0 { erg c = Cell { n: 1 }; erg d = Cell { n: 2 }; } else { erg e = Cell { n: 1 }; } \
         return 1;",
        2,
        0,
    ),
    (
        "",
        "",
        "erg i = Nest { t: Two { a: Cell { n: 1 }, b: Cell { n: 2 } }, c: Cell { n: 3 } }; return 1;",
        3,
        0,
    ),
    ("", "", "erg t = Two { a: Cell { n: 1 }, b: Cell { n: 2 } }; erg x = t.a; return x.n;", 2, 0),
    // The value, whose own drop contract runs, and both payloads.
    ("", "", "erg p = Pair.Both(Cell { n: 1 }, Cell { n: 2 }); return 1;", 3, 0),
    (
        "",
        "",
        "erg p = Pair.Both(Cell { n: 1 }, Cell { n: 2 }); return case dat p { _ => 1, };",
        3,
        0,
    ),
    // An arm that takes nothing ends the whole value.
    (
        "",
        "",
        "erg p = Pair.Both(Cell { n: 1 }, Cell { n: 2 }); \
         return case dat p { Pair.Both(_, _) => 1, Pair.One(_) => 2, Pair.Empty => 0, };",
        3,
        0,
    ),
    // The arm takes a value without a contract apart.
    (
        "",
        "",
        "erg p = Loose.Both(Cell { n: 1 }, Cell { n: 2 }); \
         return case dat p { Loose.Both(a, _) => a.n, Loose.One(b) => b.n, Loose.Empty => 0, };",
        2,
        0,
    ),
    ("", "", "erg c = Cell { n: 1 }; erg h = Holder { c: c, n: 1 }; return h.n;", 1, 0),
];

/// The types, with `body` as every drop contract, and the verb that makes a value.
fn declarations(contract: &str, bounds: &str) -> String {
    format!(
        "struct Cell {{ n: Int, }}\nperform Drop for Cell {{ {} }}\n{}{bounds} verb make(erg n: Int) \
         -> Cell {{ return Cell {{ n: n }}; }}\n",
        contract.replace("SELF", "Cell"),
        TYPES.replace("CONTRACT", &contract.replace("SELF", "Pair")),
    )
}

/// REQ-EFF-0013
#[test]
fn every_drop_contract_that_runs_prints_its_line() {
    let mut source = declarations("verb drop(ins self: SELF) { println(int: 7); }", "");
    let (mut main, mut expected) = (String::new(), Vec::new());
    for (place, (parameter, argument, body, runs, _)) in FORMS.iter().enumerate() {
        source += &format!("verb form{place}({parameter}) -> Int {{ {body} }}\n");
        main += &format!("println(int: {}); erg r{place} = form{place}({argument}); ", 100 + place);
        expected.push((100 + place).to_string());
        expected.extend(std::iter::repeat_n("7".to_owned(), *runs));
    }
    source += &format!("verb main() {{ {main}}}\n");
    checked_runs::assert_prints("release-budget", &source, &expected.join(" "));
}

/// REQ-EFF-0013
#[test]
fn a_verb_needs_one_call_for_each_drop_contract_that_runs() {
    let none = "meta bounded(max_calls: 0u32, max_call_depth: 0u32)";
    let declared = declarations(&format!("{none} verb drop(ins self: SELF) {{ }}"), none);
    for (parameter, _, body, runs, written) in FORMS {
        for (calls, accepted) in [(runs + written, true), (runs + written - 1, false)] {
            let verb = format!(
                "meta bounded(max_calls: {calls}u32, max_call_depth: 1u32) \
                 verb form({parameter}) -> Int {{ {body} }}"
            );
            let source = format!("{declared}{verb} verb main() {{ }}");
            let program = actus::parser::parse(actus::lexer::scan(&source).0).expect("it parses");
            let found = actus::semantic::analyze(&program).err();
            let found = found.map(|error| actus::diagnostics::semantic_diagnostic(&error));
            let code = found.as_ref().map(|found| found.code().to_owned());
            let expected = (!accepted).then(|| "E1130".to_owned());
            assert_eq!(code, expected, "{verb}: {found:?}");
        }
    }
}
