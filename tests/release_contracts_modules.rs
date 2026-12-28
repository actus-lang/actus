//! REQ-EFF-0013 over the modules of a program: the type with its drop contract, the generic verb
//! that ends a value and the verb that owns it lie in three of them, and a box holds the value.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

const CELLS: &str = "open struct Cell { n: Int, }
open struct Holder { erg c: Cell, k: Int, }
open perform Drop for Cell { meta effect(\"clock\") verb drop(ins self: Cell) { println(int: self.n); } }
";

fn project(tools: &str, main: &str) -> [(&'static str, String); 3] {
    let main = format!("import cells;\nimport tools;\nimport {{ open std::boxed, }};\n{main}\n");
    [
        ("src/cells/cells.act", CELLS.to_owned()),
        ("src/tools/tools.act", tools.to_owned()),
        ("src/main.act", main),
    ]
}

/// What the check says of the project, which it rejects.
fn rejected(tools: &str, main: &str) -> String {
    let files = project(tools, main);
    checked_runs::check_error(&files.each_ref().map(|(path, text)| (*path, text.as_str())))
}

const PLAIN: &str = "open verb end_it[T](dat value: T) -> Int { return 1; }\n";
const TIMED: &str =
    "meta effect(\"clock\")\nopen verb end_it[T](dat value: T) -> Int { return 1; }\n";

/// REQ-EFF-0013
#[test]
fn a_drop_contract_of_another_module_counts() {
    let found = rejected(PLAIN, "verb run(dat h: Holder) { }\nverb main() { }");
    let message = "error[E1121] at 4:10: the end of `h` runs the drop contract of `Cell`, which \
                   requires undeclared effect `clock`";
    assert!(found.contains(message), "{found}");
    let found = rejected(PLAIN, "meta realtime\nverb run(dat h: Holder) { }\nverb main() { }");
    assert!(found.contains("error[E1125] at 5:10"), "{found}");
}

/// The generic verb declares no effect, so it takes no value whose end has one.
///
/// REQ-EFF-0013
#[test]
fn a_generic_verb_of_another_module_is_judged_at_the_call_that_gives_the_type() {
    let main = "meta effect(\"clock\")\nverb run(dat c: Cell) -> Int { \
                return tools::end_it(value: dat c); }\nverb main() { }";
    let found = rejected(PLAIN, main);
    let message = "error[E1121] at 5:39: the end of a value that `tools::end_it` owns runs the drop \
                   contract of `Cell`";
    assert!(found.contains(message), "{found}");
}

/// REQ-EFF-0013
#[test]
fn a_box_ends_its_contents_with_their_drop_contract() {
    let run = "verb run(dat b: Boxed[Holder]) { }\nverb main() { }";
    let found = rejected(PLAIN, run);
    assert!(found.contains("the end of `b` runs the drop contract of `Cell`"), "{found}");
    // Without a block for the value, `box` ends what the verb handed over.
    let made = "meta effect(\"allocation\")\nverb run(dat c: Cell) -> Result[Boxed[Holder], BoxedError] { \
                return box(value: dat Holder { c: c, k: 1, }); }\nverb main() { }";
    let found = rejected(PLAIN, made);
    assert!(found.contains("error[E1121] at 5:"), "{found}");
}

/// REQ-EFF-0013
#[test]
fn a_program_that_declares_what_its_owners_do_runs() {
    let main = "meta effect(\"allocation\", \"clock\")
verb run() -> Result[Int, BoxedError] {
    erg b = box(value: dat Holder { c: Cell { n: 3, }, k: 1, })?;
    erg c = Cell { n: 4, };
    return Ok(tools::end_it(value: dat c) + b.k);
}
meta effect(\"allocation\", \"clock\")
verb main() {
    erg r = run();
    case dat r { Result.Ok(n) => { println(int: n); }, Result.Err(e) => { println(int: 99); }, };
}";
    let files = project(TIMED, main);
    let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
    checked_runs::assert_project_prints("release-contracts", &files, "4 3 2");
}
