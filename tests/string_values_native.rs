//! A `String` is a value (ADR-0156): a program that reads one twice, changes one of two bindings or
//! takes one out of an owner that ends prints the texts that the source names. Each program runs on
//! every back end that is built in, under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

const DECLARATIONS: &str = r#"
struct Item { erg name: String, erg data: Buffer, }
meta copy struct Note { erg title: String, n: Int, }
struct Cell[T] { erg v: T, }
role Show { verb show(abs self: Self) -> Int; }
perform Show for String { verb show(abs self: String) -> Int { println(string: self); return 1; } }
verb look[T: Show](abs item: T) -> Int { return show(self: abs item); }
verb put[T](dat v: T) -> Cell[T] { return Cell[T] { v: v, }; }
verb change(ins t: String, abs old: String) { t = "new"; println(string: old); }
verb renew(ins t: String) -> String { t = "new"; return "old"; }
verb show_two(abs x: String, erg y: String) { println(string: x); println(string: y); }
verb made(ins t: String) -> Item { t = "new"; return Item { name: "i", data: Buffer[1], }; }
verb show_beside(abs x: String, abs i: Item, erg n: Int) { println(string: x); }
verb name_of(abs i: Item) -> String { return i.name; }
verb renamed(abs i: Item) -> Item { return Item { name: i.name, data: Buffer[4], }; }
verb load(erg n: Int) -> Result[String, String] { if n > 0 { return Err("bad"); } return Ok("ok"); }
verb chain(abs d: String, erg n: Int) -> Result[String, String] {
    erg t = load(n: n)?;
    return Ok(if n == 0 { t } else { d });
}
"#;

/// REQ-COPY-0034, REQ-COPY-0035, REQ-CG-0038
#[test]
fn a_string_keeps_its_text_in_every_place_that_read_it() {
    for (label, body, expected) in [
        (
            "binding",
            "erg a = \"a\"; erg b = a; a = \"z\"; println(string: a); println(string: b);",
            "z a",
        ),
        (
            "arms",
            "erg a = \"a\"; erg b = a; for erg c in 0..3 { if c == 1 { b = \"y\"; } else { \
             case c { 2 => { a = \"z\"; b = a; }, _ => { }, }; } println(string: b); } println(string: a);",
            "a y z z",
        ),
        (
            "loop",
            "erg t = \"one\"; for erg i in 0..2 { erg n = show(self: dat t); } println(string: t);",
            "one one one",
        ),
        (
            "lent",
            "erg a = \"a\"; erg b = a; change(t: ins a, old: a); println(string: a); println(string: b);",
            "a new a",
        ),
        (
            "elements",
            "erg a = Array[String, 2](); a[0] = \"x\"; a[1] = a[0]; erg b = copy(value: abs a); \
             a[0] = \"n\"; println(string: a[0]); println(string: a[1]); println(string: b[0]);",
            "n x x",
        ),
        (
            "copied",
            "erg a = Note { title: \"t\", n: 3, }; erg b = copy(value: abs a); b.title = \"u\"; \
             println(string: a.title); println(string: b.title); println(int: b.n);",
            "t u 3",
        ),
        (
            "written-order",
            "erg a = \"a\"; show_two(x: abs a, y: renew(t: ins a)); a = \"a\"; \
             show_two(x: a, y: renew(t: ins a)); a = \"a\"; \
             erg n = Note { title: a, n: show(self: renew(t: ins a)), }; println(string: n.title);",
            "a old a old old a",
        ),
        (
            "before-a-step",
            "erg a = \"a\"; erg k = 1; show_beside(x: abs a, i: abs made(t: ins a), \
             n: if k == 9 { return 1; } else { 2 });",
            "a",
        ),
        (
            "ended-owner",
            "erg a = Item { name: \"k\", data: Buffer[2], }; erg n = name_of(i: abs a); \
             erg b = renamed(i: abs a); drop(a); println(string: n); println(string: b.name);",
            "k k",
        ),
        (
            "payload",
            "erg o = Option[String].Some(\"v\"); erg s = case dat o { Option.Some(x) => x, \
             Option.None => \"w\", }; println(string: s);",
            "v",
        ),
        (
            "generic",
            "erg t = \"g\"; erg c = put(v: dat t); erg n = look(item: abs t); println(string: c.v);",
            "g g",
        ),
        (
            "question",
            "erg d = \"d\"; for erg n in 0..2 { erg r = chain(d: d, n: n); case dat r { \
             Result.Ok(x) => { println(string: x); }, Result.Err(e) => { println(string: e); }, }; } \
             println(string: d);",
            "ok bad d",
        ),
    ] {
        let source = format!("{DECLARATIONS}\nverb main() -> Int {{ {body} return 0; }}\n");
        assert_prints(&format!("string-{label}"), &source, expected);
    }
}
