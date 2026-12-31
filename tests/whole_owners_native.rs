//! The drop contract of an owner runs once, with a whole value, also when a part of the owner left
//! and was put back (REQ-CLEAN-0107 in ADR-0027). The programs run under valgrind.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints, check_error};

/// The contract of `Tag` prints its number, the one of `Page` its number and that of its tag, and
/// the one of `Act` prints 77.
const DECLARED: &str = "struct Tag { id: Int, }
perform Drop for Tag { verb drop(ins self: Tag) { println(int: 0 - self.id); } }
struct Page { erg tag: Tag, n: Int, }
perform Drop for Page { verb drop(ins self: Page) { println(int: self.n * 100 + self.tag.id); } }
struct Book { erg page: Page, erg tag: Tag, }
enum Act { Send(Tag), Two(Tag, Tag), Count(Int), Idle, }
perform Drop for Act { verb drop(ins self: Act) { println(int: 77); } }
verb tag(erg id: Int) -> Tag { return Tag { id: id, }; }
verb page(erg n: Int) -> Page { return Page { tag: tag(id: n), n: n, }; }
verb pages() -> Array[Page, 2] { erg a = Array[Page, 2]();
a[0] = page(n: 1); a[1] = page(n: 2); return a; }
verb seen(abs t: Tag) -> Int { return 10 + t.id; }
verb take(dat t: Tag) { println(int: t.id); }
verb tag_of(dat page: Page) -> Tag { erg p = page; erg t = p.tag; p.tag = tag(id: 9); return t; }
";

fn assert_runs(label: &str, body: &str, expected: &str) {
    let source = format!(
        "{DECLARED}verb go(erg k: Int) -> Int {{ {body} return 0; }}\nverb main() {{ go(k: 3); }}\n"
    );
    assert_prints(label, &source, expected);
}

/// REQ-CLEAN-0107, REQ-CLEAN-0038
/// GitHub issue #419
#[test]
fn a_contract_runs_once_with_the_part_that_was_put_back() {
    assert_runs("handed", "erg t = tag_of(page: dat page(n: 1)); println(int: 5);", "109 -9 5 -1");
    assert_runs(
        "scope",
        "erg p = page(n: 1); take(t: dat p.tag); p.tag = tag(id: 2);",
        "1 -1 102 -2",
    );
    assert_runs(
        "dropped",
        "erg p = page(n: 1); take(t: dat p.tag); p.tag = tag(id: 2); drop(p); println(int: 5);",
        "1 -1 102 -2 5",
    );
    assert_runs(
        "nested",
        "erg b = Book { page: page(n: 1), tag: tag(id: 4), }; take(t: dat b.page.tag); \
         b.page.tag = tag(id: 2); take(t: dat b.tag);",
        "1 -1 4 -4 102 -2",
    );
    assert_runs(
        "looped",
        "erg p = page(n: 1); for erg i in 2..4 { take(t: dat p.tag); p.tag = tag(id: i); \
         if i == 3 { return 1; } }",
        "1 -1 2 -2 103 -3",
    );
    assert_runs(
        "swapped",
        "erg p = page(n: 1); erg q = page(n: 2); erg t = p.tag; p.tag = q.tag; q.tag = t;",
        "201 -1 102 -2",
    );
}

/// REQ-CLEAN-0107
/// GitHub issue #419
#[test]
fn an_arm_that_takes_nothing_runs_the_contract_of_the_enum() {
    for (label, made, arm, expected) in [
        ("unnamed", "Act.Send(tag(id: 1))", "Act.Send(_) => { println(int: 5); }", "5 77 -1 6"),
        ("pair", "Act.Two(tag(id: 1), tag(id: 2))", "Act.Two(_, _) => {}", "77 -2 -1 6"),
        ("scalar", "Act.Count(8)", "Act.Count(n) => { println(int: n); }", "8 77 6"),
        ("idle", "Act.Idle", "Act.Idle => { println(int: 5); }", "5 77 6"),
        ("left", "Act.Count(8)", "Act.Count(n) => { if n > 2 { return n; } }", "77"),
        ("other", "Act.Send(tag(id: 1))", "Act.Idle => {}", "77 -1 6"),
    ] {
        let body = format!("erg a = {made}; case dat a {{ {arm}, _ => {{}}, }}; println(int: 6);");
        assert_runs(label, &body, expected);
    }
}

/// `ref` names a part and takes nothing out of the new value that the part is in.
/// REQ-OWN-0105, REQ-CLEAN-0107
#[test]
fn a_part_that_ref_names_stays_in_its_value() {
    let seen = |part: &str| format!("println(int: seen(t: abs {part}));");
    for (label, body, expected) in [
        ("argument", seen("ref page(n: 1).tag"), "101 -1 11"),
        ("grouped", seen("(ref page(n: 1).tag)"), "101 -1 11"),
        ("whole", seen("(ref page(n: 1)).tag"), "101 -1 11"),
        ("element", seen("ref pages()[1].tag"), "0 0 0 0 202 -2 101 -1 12"),
        ("statement", "ref page(n: 1).tag;".to_owned(), "101 -1"),
        ("scalar", "println(int: (ref page(n: 1)).n);".to_owned(), "101 -1 1"),
    ] {
        assert_runs(label, &body, expected);
    }
}

/// REQ-CLEAN-0107
/// GitHub issue #419
#[test]
fn the_contents_of_a_box_end_whole() {
    let project = |body: &str| {
        format!(
            "import {{ open std::boxed, }};\n{DECLARED}meta effect(\"allocation\")\n\
             verb go() -> Result[Int, BoxedError] {{\n\
             erg p = box(value: dat Page {{ tag: tag(id: 1), n: 1, }})?;\n{body}\n\
             return Result[Int, BoxedError].Ok(1);\n}}\n\
             meta effect(\"allocation\")\nverb main() -> Int {{ erg r = go();\n\
             return case r {{ Result.Ok(_) => 0, Result.Err(_) => 1, }}; }}\n"
        )
    };
    let put_back = project("take(t: dat p.tag); p.tag = tag(id: 2);");
    assert_project_prints("boxed", &[("src/main.act", &put_back)], "1 -1 102 -2");
    let errors = check_error(&[("src/main.act", &project("take(t: dat p.tag);"))]);
    assert!(errors.contains("E1175"), "{errors}");
    assert!(errors.contains("`p` ends here without its part `tag`"), "{errors}");
}
