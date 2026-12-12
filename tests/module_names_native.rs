//! A name means one declaration: the one that its module declares, opens or selects, or the one
//! of the module that its path leads to. Every program runs on every back end, under valgrind
//! when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_project_prints, check_error};

const LOG: &str = "\"\"\"A log.\"\"\"
open const BASE: Int = 10;
open struct Entry { n: Int, }
open verb put(erg n: Int) -> Int { return 1000 + n; }
open verb entry() -> Entry { return Entry { n: 1, }; }
";

/// `fast` imports `log` under its own name and declares what `log` declares.
const FAST: &str = "\"\"\"A fast log.\"\"\"
import { log, };
const HIDDEN: Int = 1;
open const BASE: Int = 20;
open const SUM: Int = log::BASE + BASE + HIDDEN;
open struct Entry { pad: u64, n: Int, }
open verb put(erg n: Int) -> Int { return log::put(n: n) + 1; }
open verb entry() -> Entry { return Entry { pad: 9u64, n: log::entry().n + 1, }; }
open verb first() -> log::Entry { return log::entry(); }
";

/// REQ-MOD-0026, REQ-MOD-0010
#[test]
fn an_alias_names_the_module_that_it_is_written_for() {
    let main = "import { fast as log, };
verb main() -> Int {
    println(int: log::put(n: 3)); println(int: log::BASE); println(int: log::SUM);
    erg e = log::entry();
    erg other: log::Entry = log::Entry { pad: 1u64, n: 5, };
    println(int: e.n + other.n); println(int: log::first().n);
    return 0;
}
";
    let files = [("src/main.act", main), ("src/fast/fast.act", FAST), ("src/log/log.act", LOG)];
    assert_project_prints("alias", &files, "1004 20 31 7 1");
}

/// The same in a module, which also imports the module that its alias is named like.
///
/// REQ-MOD-0026, REQ-MOD-0010
#[test]
fn an_alias_in_a_module_names_the_module_that_it_is_written_for() {
    let user = "\"\"\"A user.\"\"\"
import { fast as log, log as slow, };
open verb go() -> Int {
    println(int: log::put(n: 3)); println(int: slow::put(n: 3));
    println(int: log::SUM); println(int: slow::BASE);
    erg a = log::entry(); erg b: slow::Entry = slow::entry();
    return a.n * 10 + b.n;
}
";
    let main = "import { user, };\nverb main() -> Int { println(int: user::go()); return 0; }\n";
    let files = [
        ("src/main.act", main),
        ("src/user/user.act", user),
        ("src/fast/fast.act", FAST),
        ("src/log/log.act", LOG),
    ];
    assert_project_prints("module-alias", &files, "1004 1003 31 10 21");
}

/// The files of a module bind a name to one module, also when each of them uses its own.
///
/// REQ-MOD-0026
#[test]
fn two_files_of_a_module_bind_a_name_to_one_module() {
    let file = |import: &str, verb: &str| {
        format!(
            "\"\"\"A file.\"\"\"\nimport {{ {import}, }};\nopen verb {verb}() -> Int {{ return log::put(n: 1); }}\n"
        )
    };
    let main = "import { user, };\nverb main() -> Int { println(int: user::one() + user::two()); return 0; }\n";
    let project = |first: &str, second: &str| {
        [
            ("src/main.act", main.to_owned()),
            ("src/user/user.act", "open one;\nopen two;\n".to_owned()),
            ("src/user/one.act", file(first, "one")),
            ("src/user/two.act", file(second, "two")),
            ("src/fast/fast.act", FAST.to_owned()),
            ("src/log/log.act", LOG.to_owned()),
        ]
    };
    let same = project("fast as log", "fast as log");
    let same = same.each_ref().map(|(path, text)| (*path, text.as_str()));
    assert_project_prints("same-name", &same, "2004");
    let other = project("fast as log", "log");
    let error = check_error(&other.each_ref().map(|(path, text)| (*path, text.as_str())));
    assert!(error.contains("src/user/two.act: error[E1115]"), "{error}");
}

/// Two modules that each call a generic verb of the other under the name that the other one's
/// alias has here.
///
/// REQ-MOD-0026, REQ-CG-0017
#[test]
fn a_generic_verb_is_the_one_of_the_module_that_its_alias_names() {
    let low = "\"\"\"A module.\"\"\"\nopen struct Cell { n: Int, }\n\
        open verb tag[T](abs v: T) -> Int { return 1; }\n\
        open verb own() -> Int { erg c = Cell { n: 1, }; return tag(v: abs c); }\n";
    let high = "\"\"\"A module.\"\"\"\nimport { low, };\n\
        open verb tag[T](abs v: T) -> Int { return 2; }\n\
        open verb own() -> Int { erg c = low::Cell { n: 1, }; return low::tag(v: abs c) * 10 + tag(v: abs c); }\n";
    let main = "import { high as low, low as high, };
verb main() -> Int {
    erg c = high::Cell { n: 1, };
    println(int: low::tag(v: abs c)); println(int: high::tag(v: abs c));
    println(int: low::own()); println(int: high::own());
    return 0;
}
";
    let files = [("src/main.act", main), ("src/high/high.act", high), ("src/low/low.act", low)];
    assert_project_prints("swapped", &files, "2 1 12 1");
}

/// A verb of the program, and a module that opens another module with a verb of that name.
///
/// REQ-MOD-0008, REQ-MOD-0026
#[test]
fn what_a_module_opens_is_no_declaration_of_the_program() {
    let opener = "\"\"\"A module.\"\"\"\nimport { open log, };\n\
        open verb twice(erg n: Int) -> Int { return put(n: n) * 2; }\n";
    let main = "import { opener, };\n\
        verb put(erg n: Int) -> Int { return n; }\n\
        verb main() -> Int { println(int: put(n: 3)); println(int: opener::twice(n: 3)); return 0; }\n";
    let files =
        [("src/main.act", main), ("src/opener/opener.act", opener), ("src/log/log.act", LOG)];
    assert_project_prints("opened-inside", &files, "3 2006");
}

/// A private declaration of an opened module is not offered, so it takes no name of the module
/// that opens it; nor does one of a module that is imported as a namespace.
///
/// REQ-MOD-0026, REQ-MOD-0021
#[test]
fn a_private_declaration_of_an_import_takes_no_name() {
    let lib = "\"\"\"A library.\"\"\"\nstruct Cell { n: u16, }\n\
        open verb own() -> Int { erg c = Cell { n: 7u16, }; return c.n as Int; }\n";
    let user = |import: &str, own: &str| {
        format!(
            "\"\"\"A user.\"\"\"\nimport {{ {import}, }};\nstruct Cell {{ erg b: Buffer, n: Int, }}\n\
             open verb go() -> Int {{ erg c = Cell {{ b: Buffer[4], n: 9, }}; return c.n * 10 + {own}(); }}\n"
        )
    };
    let main = "import { user, };\nverb main() -> Int { println(int: user::go()); return 0; }\n";
    for (label, import, own) in [("opened", "open lib", "own"), ("namespace", "lib", "lib::own")] {
        let user = user(import, own);
        let files =
            [("src/main.act", main), ("src/user/user.act", &user), ("src/lib/lib.act", lib)];
        assert_project_prints(label, &files, "97");
    }
}

/// REQ-MOD-0021, REQ-TYPE-0026
#[test]
fn a_type_of_the_language_keeps_its_name_beside_a_module() {
    for open in ["", "open "] {
        let lib = format!(
            "\"\"\"A library.\"\"\"\n{open}enum Option {{ Yes(Int), No, }}\n{open}struct Region {{ n: Int, }}\n\
             open verb go() -> Int {{ erg o = Option.Yes(3); erg r = Region {{ n: 2, }}; \
             return r.n + case abs o {{ Option.Yes(n) => n, Option.No => 0, }}; }}\n"
        );
        let main = "import { lib, };
verb main() -> Int {
    println(int: lib::go());
    erg o: Option[Int] = Option[Int].Some(4);
    println(int: case abs o { Option.Some(n) => n, Option.None => 0, });
    return 0;
}
";
        let files = [("src/main.act", main), ("src/lib/lib.act", lib.as_str())];
        assert_project_prints("language", &files, "5 4");
    }
}

/// A signature names the types of the modules that its module imports, whether the program
/// selects them or not; the program names only what it selects.
///
/// REQ-MOD-0026, REQ-MOD-0018
#[test]
fn a_selected_verb_gives_a_type_that_the_program_does_not_select() {
    let main = |body: &str| format!("import {{ log {{ entry }}, }};\n{body}\n");
    let accepted = main("verb main() -> Int { erg e = entry(); println(int: e.n); return 0; }");
    let files = [("src/main.act", accepted.as_str()), ("src/log/log.act", LOG)];
    assert_project_prints("selected", &files, "1");
    let rejected = main(
        "verb read(abs e: Entry) -> Int { return e.n; }\nverb main() -> Int { erg e = entry(); return read(e: abs e); }",
    );
    let error = check_error(&[("src/main.act", rejected.as_str()), ("src/log/log.act", LOG)]);
    assert!(error.contains("src/main.act: error[E1023]"), "{error}");
}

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

/// A module imports a sibling directory whose facade holds the declarations, by its path, under
/// an alias, open and selecting.
///
/// REQ-MOD-0029
#[test]
fn a_module_uses_what_the_facade_of_its_sibling_declares() {
    let app = "\"\"\"An application.\"\"\"\nopen core;\nopen ui;\n";
    let core = "\"\"\"The core.\"\"\"
open const BASE: Int = 100;
open struct P { n: Int, }
open verb make(erg n: Int) -> P { return P { n: hidden(n: n), }; }
verb hidden(erg n: Int) -> Int { return n * 2; }
";
    let ui = |import: &str, path: &str| {
        format!(
            "\"\"\"The interface.\"\"\"
import {{ {import}, }};
verb read(abs p: {path}P) -> Int {{ return p.n + {path}BASE; }}
open verb draw(erg n: Int) -> Int {{ erg p = {path}make(n: n); return read(p: abs p); }}
"
        )
    };
    let main =
        "import { app::ui, };\nverb main() -> Int { println(int: ui::draw(n: 3)); return 0; }\n";
    for (label, import, path) in [
        ("path", "app::core", "core::"),
        ("alias", "app::core as base", "base::"),
        ("open", "open app::core", ""),
        ("selected", "app::core { P, BASE, make }", ""),
    ] {
        let ui = ui(import, path);
        let files = [
            ("src/main.act", main),
            ("src/app/app.act", app),
            ("src/app/core/core.act", core),
            ("src/app/ui/ui.act", ui.as_str()),
        ];
        assert_project_prints(label, &files, "106");
    }
    let hidden = ui("app::core", "core::").replace("core::make", "core::hidden");
    let error = check_error(&[
        ("src/main.act", main),
        ("src/app/app.act", app),
        ("src/app/core/core.act", core),
        ("src/app/ui/ui.act", hidden.as_str()),
    ]);
    assert!(error.contains("src/app/ui/ui.act: error[E1119]"), "{error}");
}

/// The variable of a pattern is no name of another module, wherever the `case` stands.
///
/// REQ-MOD-0005
#[test]
fn a_pattern_in_a_header_or_an_index_declares_its_variable() {
    let ui = "\"\"\"The interface.\"\"\"
open verb draw(abs o: Option[Int]) -> Int {
    erg s = 0;
    for erg i in 0..(case abs o { Option.Some(limit) => limit, _ => 1, }) { s += i; }
    return s;
}
open verb put(abs o: Option[Int]) -> Int {
    erg a = Array[Int, 4]();
    a[case abs o { Option.Some(limit) => limit, _ => 1, }] = 7;
    return a[2];
}
";
    let main = "import { app::ui, };
verb main() -> Int {
    erg a = Option[Int].Some(4);
    erg b = Option[Int].Some(2);
    println(int: ui::draw(o: abs a));
    println(int: ui::put(o: abs b));
    return 0;
}
";
    let files = [
        ("src/main.act", main),
        ("src/app/app.act", "\"\"\"An application.\"\"\"\nopen core;\nopen ui;\n"),
        (
            "src/app/core/core.act",
            "\"\"\"The core.\"\"\"\nopen verb limit() -> Int { return 5; }\n",
        ),
        ("src/app/ui/ui.act", ui),
    ];
    assert_project_prints("pattern-names", &files, "6 7");
}

/// What a C function gives is a view of any place in every module, and so is what the verbs give
/// that hand it on.
///
/// REQ-VIEW-0116
#[test]
fn a_foreign_view_is_one_in_every_module() {
    let glass = "\"\"\"A line.\"\"\"
open struct Line { \"\"\"What is seen.\"\"\" b: Option[abs Buffer], \"\"\"The bytes.\"\"\" t: Array[u8, 4], }
\"\"\"All bytes.\"\"\"
open unsafe extern \"C\" verb all(abs l: Line) -> abs Buffer;
\"\"\"The bytes of a line.\"\"\"
open verb bytes(abs l: Line) -> abs Buffer { return ref all(l: abs l); }
";
    let far = "import { app::glass, };
\"\"\"The bytes, from afar.\"\"\"
open verb again(abs l: glass::Line) -> Option[abs Buffer] { return Option[abs Buffer].Some(glass::bytes(l: abs l)); }
";
    for value in [
        "Option[abs Buffer].Some(glass::all(l: abs l))",
        "Option[abs Buffer].Some(glass::bytes(l: abs l))",
        "far::again(l: abs l)",
    ] {
        let main = format!(
            "import {{ app::glass, app::far, }};
verb keep(ins l: glass::Line) {{ l.b = {value}; }}
verb main() -> Int {{ return 0; }}
"
        );
        let files = [
            ("src/main.act", main.as_str()),
            ("src/app/app.act", "\"\"\"An application.\"\"\"\nopen glass;\nopen far;\n"),
            ("src/app/glass/glass.act", glass),
            ("src/app/far/far.act", far),
        ];
        let error = check_error(&files);
        assert!(error.contains("error[E1018]"), "{value}: {error}");
    }
}

/// The method that a call takes is told by its role, and not by the name of a C function of a
/// module that the program imports.
///
/// REQ-VIEW-0116, REQ-MOD-0026
#[test]
fn a_method_is_no_c_function_of_its_name() {
    let far = "\"\"\"C functions.\"\"\"
\"\"\"A value.\"\"\"
open struct S { n: Int, }
\"\"\"What C gives.\"\"\"
open unsafe extern \"C\" verb get(abs s: S) -> abs S;
unsafe extern \"C\" verb getpid() -> Int;
\"\"\"Makes a value.\"\"\"
open verb make(erg n: Int) -> S { return S { n: n + getpid() - getpid(), }; }
";
    let main = "import { far, };
struct It { n: Int, erg b: Buffer, }
struct P { abs src: It, erg out: Buffer, n: Int, }
role Get { verb get(abs self: Self) -> P; }
perform Get for P {
    verb get(abs self: P) -> P { return P { src: self.src, out: Buffer[2], n: self.n + 1, }; }
}
verb pick(abs p: P) -> P {
    erg s = far::make(n: 4);
    return P { src: p.src, out: Buffer[2], n: p.n + s.n, };
}
verb main() -> Int {
    erg i = It { n: 100, b: Buffer[2], };
    erg p = P { src: i, out: Buffer[1], n: 1, };
    erg q = P { src: i, out: Buffer[1], n: 2, };
    p = get(self: abs p);
    q = pick(p: abs q);
    println(int: p.n + p.src.n);
    println(int: q.n + q.src.n);
    return 0;
}
";
    let files = [("src/main.act", main), ("src/far/far.act", far)];
    assert_project_prints("method-name", &files, "102 106");
}

/// A module calls the verb that it declares, whatever the types of another module perform there.
///
/// REQ-TYPE-0051
#[test]
fn a_verb_of_the_module_stands_before_a_method_of_another_module() {
    let cells = "\"\"\"Cells.\"\"\"
open role Tell { verb go(abs self: Self) -> Int; verb say(abs self: Self) -> Int; }
\"\"\"One cell.\"\"\"
open struct Cell { n: Int, }
perform Tell for Cell { verb go(abs self: Cell) -> Int { return 9; } verb say(abs self: Cell) -> Int { return self.n; } }
\"\"\"What a participant tells.\"\"\"
open verb show[T: Tell](abs t: T) -> Int { return go(self: abs t) * 10 + say(self: abs t); }
";
    for import in ["cells", "open cells"] {
        let cell = if import == "cells" { "cells::Cell" } else { "Cell" };
        let main = format!(
            "import {{ {import}, }};
verb go(abs self: {cell}) -> Int {{ return 5; }}
verb main() -> Int {{
    erg c = {cell} {{ n: 4, }};
    println(int: go(self: abs c));
    println(int: say(self: abs c));
    println(int: cells::show(t: abs c));
    return 0;
}}
"
        );
        let files = [("src/main.act", main.as_str()), ("src/cells/cells.act", cells)];
        assert_project_prints("own-verb", &files, "5 4 94");
    }
}
