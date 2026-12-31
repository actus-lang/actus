//! A role method and a verb, or an action of the language, of one name: what a call gives is the
//! answer of the callee that the call takes (ADR-0148, ADR-0152).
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

/// The method `tag` of `Cell`, a verb `tag` that takes another type and a generic verb, which takes
/// its type argument from what a call offers.
const TAGS: &str = r#"
struct Cell { n: Int, }
struct Other { n: Int, }
struct Pair { a: Bool, b: Bool, }
struct Trio { a: Int, b: Int, }
role Tag { verb tag(abs self: Self) -> Int; verb pair(abs self: Self) -> Pair; }
perform Tag for Cell {
    verb tag(abs self: Cell) -> Int { return self.n; }
    verb pair(abs self: Cell) -> Pair { return Pair { a: true, b: false, }; }
}
verb tag(abs self: Other) -> Bool { return self.n > 0; }
verb pair(abs self: Other) -> Trio { return Trio { a: self.n, b: 2, }; }
verb same[T](erg x: T) -> T { return x; }
"#;

/// A question about the type of a call asks what the call names, before and after its judgement.
/// REQ-CG-0095, REQ-TYPE-0084
#[test]
fn a_call_offers_what_the_method_that_it_takes_gives() {
    let source = format!(
        "{TAGS}verb main() -> Int {{\n\
         erg c = Cell {{ n: 7, }};\n\
         println(int: same(x: tag(self: abs c)));\n\
         if pair(self: abs c).a {{ println(int: 1); }}\n\
         if same(x: pair(self: abs c).a) {{ println(int: 2); }}\n\
         if same(x: tag(self: abs Other {{ n: 3, }})) {{ println(int: 3); }}\n\
         return 0;\n}}\n"
    );
    assert_prints("offered", &source, "7 1 2 3");
}

/// A role method can have the name of an action of the language: the receiver says which one a call
/// takes, for every action alike.
/// REQ-CG-0095, REQ-TYPE-0012
#[test]
fn a_method_with_the_name_of_an_action_of_the_language_is_called() {
    let methods = [
        ("append", 1),
        ("box", 2),
        ("buffer_length", 3),
        ("copy", 4),
        ("crc32", 5),
        ("flush", 7),
        ("place", 8),
        ("print", 9),
        ("println", 10),
        ("raw_slice", 11),
        ("size_of", 12),
    ];
    let declared = methods
        .map(|(name, _)| format!("verb {name}(abs self: Self, erg value: Int) -> Int; "))
        .concat();
    let performed = methods
        .map(|(name, by)| {
            format!(
                "verb {name}(abs self: Cell, erg value: Int) -> Int {{ return self.n * {by} + value; }}\n"
            )
        })
        .concat();
    let calls = methods
        .map(|(name, _)| {
            format!("sum += {name}(self: abs c, value: 0);\n{name}(self: abs c, value: 1);\n")
        })
        .concat();
    let source = format!(
        "struct Cell {{ n: Int, }}\nrole Acts {{ {declared}}}\nperform Acts for Cell {{\n{performed}}}\n\
         verb main() -> Int {{\nerg c = Cell {{ n: 1, }};\nerg sum = 0;\n{calls}println(int: sum);\n\
         return 0;\n}}\n"
    );
    assert_prints("actions", &source, "72");
}

/// Two roles declare a method of one name, and one method calls the other.
/// REQ-CG-0095, REQ-EFF-0004
#[test]
fn a_realtime_method_calls_the_method_of_its_name_of_another_role() {
    let source = r#"
struct Near { n: Int, }
struct Far { n: Int, }
role First { verb seek(abs self: Self, abs other: dynamic Second) -> Int; }
role Second { verb seek(abs self: Self) -> Int; }
perform Second for Far { meta realtime verb seek(abs self: Far) -> Int { return self.n; } }
perform First for Near {
    meta realtime verb seek(abs self: Near, abs other: dynamic Second) -> Int {
        return seek(self: abs other) + self.n;
    }
}
verb main() -> Int {
    erg near = Near { n: 1, };
    erg far = Far { n: 2, };
    println(int: seek(self: abs near, other: abs far));
    return 0;
}
"#;
    assert_prints("roles", source, "3");
}

/// The arguments of a raw slice are named, so their order says nothing.
/// REQ-CG-0095, REQ-CG-0090
#[test]
fn a_raw_slice_takes_its_buffer_by_the_label() {
    let source = r#"
verb head(abs input: Buffer) -> abs Buffer {
    return raw_slice(length: 2, start: 1, buffer: abs input);
}
verb main() -> Int {
    erg b = Buffer[4];
    b[1] = 9u8;
    abs v = ref head(input: abs b);
    println(int: v[0] as Int);
    println(int: buffer_length(buffer: abs v));
    return 0;
}
"#;
    assert_prints("slice", source, "9 2");
}
