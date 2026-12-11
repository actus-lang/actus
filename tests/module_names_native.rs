//! A name means one declaration: the one that its module declares, opens or selects, or the one
//! of the module that its path leads to. Every program runs on every back end, under valgrind
//! when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::check_error;

/// A path that leads to no declaration is not cut down to its last name, which is one of another
/// module.
///
/// REQ-TYPE-0026
#[test]
fn a_path_that_leads_nowhere_names_nothing() {
    let parts = "\"\"\"A role.\"\"\"\nopen role Tell { verb tell(abs self: Self) -> Int; }\nopen struct Cell { n: Int, }\n";
    let lib = "\"\"\"A library.\"\"\"\nopen verb go() -> Int { return 1; }\n";
    for (declaration, code) in [
        (
            "struct Own { n: Int, } perform lib::Tell for Own { verb tell(abs self: Own) -> Int { return 1; } }",
            "E1056",
        ),
        ("verb take(abs c: lib::Cell) -> Int { return 1; }", "E1023"),
        ("verb show[T: lib::Tell](abs t: T) -> Int { return 1; }", "E1056"),
    ] {
        let main = format!(
            "import {{ open parts, lib, }};\n{declaration}\nverb main() -> Int {{ return lib::go(); }}\n"
        );
        let error = check_error(&[
            ("src/main.act", main.as_str()),
            ("src/parts/parts.act", parts),
            ("src/lib/lib.act", lib),
        ]);
        assert!(error.contains(&format!("src/main.act: error[{code}]")), "{declaration}: {error}");
    }
}
