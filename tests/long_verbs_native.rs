//! A verb may hold as many statements as its author writes (ADR-0052,
//! REQ-CG-0041): statements that follow one another are lowered without
//! nesting. Each program runs on every back end that is built in.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// A verb with `statement` written `count` times after one another, where `#`
/// is the number of the copy.
fn repeated(statement: &str, count: usize) -> String {
    let statements =
        (0..count).map(|copy| statement.replace('#', &copy.to_string())).collect::<Vec<_>>();
    format!(
        "verb load(erg n: Int) -> Result[Int, Int] {{ return Ok(n); }}\n\
         verb run(erg n: Int) -> Result[Int, Int] {{\n    erg x = 0;\n{}\n    return Ok(x);\n}}\n\
         verb main() -> Int {{ erg r = run(n: 1); \
         println(int: case dat r {{ Result.Ok(v) => v, Result.Err(e) => e, }}); return 0; }}\n",
        statements.join("\n")
    )
}

/// REQ-CG-0041
#[test]
fn a_verb_holds_many_statements_with_branches() {
    for (label, statement) in [
        ("if", "if n == 1 { x += 1; } else { x += 2; }"),
        ("value", "erg v# = if n == 1 { 1 } else { x }; x += v#;"),
        ("case", "case n { 1 => { x += 1; }, _ => { x += 2; }, };"),
        ("try", "x += load(n: n)?;"),
        ("loop", "for erg k#: Int in 0..1 { x += 1; }"),
    ] {
        assert_prints(&format!("long-{label}"), &repeated(statement, 1200), "1200");
    }
}
