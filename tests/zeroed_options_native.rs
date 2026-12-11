//! The tags of `Option` are `None` = 0 and `Some` = 1 (REQ-CG-0033), so an
//! `Option` inside a zeroed value is `None` without any code that makes it
//! one. The programs run on every back end, under valgrind when it is
//! installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// One verb for each payload type: the payload of `Some`, or a number of its
/// own for `None`.
const READERS: &str = r#"
struct Point { x: Int, y: Int, }
struct Name { erg text: Buffer, n: Int, }
struct Cell { n: Int, held: Option[Int], erg text: Option[Buffer], }
enum Signal { Level { at: Int, next: Option[Int], }, Silent, }
enum Switch { Off, On, }

perform Drop for Name { verb drop(ins self: Name) { println(int: 900 + self.n); } }

verb number(abs o: Option[Int]) -> Int {
    return case abs o { Option.Some(n) => n, Option.None => -1, };
}
verb flag(abs o: Option[Bool]) -> Int {
    return case abs o { Option.Some(b) => if b { 1 } else { 0 }, Option.None => -2, };
}
verb byte(abs o: Option[u8]) -> Int {
    return case abs o { Option.Some(b) => b as Int, Option.None => -3, };
}
verb wide(abs o: Option[u64]) -> Int {
    return case abs o { Option.Some(n) => n as Int, Option.None => -4, };
}
verb buffer(abs o: Option[Buffer]) -> Int {
    return case abs o { Option.Some(b) => buffer_length(buffer: abs b), Option.None => -5, };
}
verb point(abs o: Option[Point]) -> Int {
    return case abs o { Option.Some(p) => p.x, Option.None => -6, };
}
verb name(abs o: Option[Name]) -> Int {
    return case abs o { Option.Some(p) => p.n, Option.None => -7, };
}
verb switch(abs o: Option[Switch]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => -8, };
}
verb inner(abs o: Option[Option[Int]]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => -9, };
}
verb outcome(abs o: Option[Result[Int, Int]]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => -10, };
}
verb string(abs o: Option[String]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => -11, };
}
verb array(abs o: Option[Array[Int, 3]]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => -12, };
}
verb view(abs o: Option[abs Buffer]) -> Int {
    return case abs o { Option.Some(b) => buffer_length(buffer: abs b), Option.None => -13, };
}
verb signal(abs s: Signal) -> Int {
    return case abs s {
        Signal.Level { at: at, next: next } => at + number(o: abs next),
        Signal.Silent => 50,
    };
}
"#;

/// `READERS` and a `main` that does `body`.
fn assert_main_prints(label: &str, body: &str, expected: &str) {
    let source = format!("{READERS}\nverb main() -> Int {{\n{body}\n    return 0;\n}}\n");
    assert_prints(label, &source, expected);
}

/// BUG-0277, REQ-TYPE-0033, REQ-CG-0033
#[test]
fn an_element_that_was_never_written_is_none_for_every_payload() {
    assert_main_prints(
        "payloads",
        "    erg a = Array[Option[Int], 3]();   println(int: number(o: abs a[2]));
    erg b = Array[Option[Bool], 3]();  println(int: flag(o: abs b[1]));
    erg c = Array[Option[u8], 3]();    println(int: byte(o: abs c[0]));
    erg d = Array[Option[u64], 3]();   println(int: wide(o: abs d[2]));
    erg e = Array[Option[Buffer], 3](); println(int: buffer(o: abs e[1]));
    erg f = Array[Option[Point], 3](); println(int: point(o: abs f[0]));
    erg g = Array[Option[Name], 3]();  println(int: name(o: abs g[2]));
    erg h = Array[Option[Switch], 3](); println(int: switch(o: abs h[1]));
    erg i = Array[Option[Option[Int]], 3](); println(int: inner(o: abs i[0]));
    erg j = Array[Option[Result[Int, Int]], 3](); println(int: outcome(o: abs j[2]));
    erg k = Array[Option[String], 3](); println(int: string(o: abs k[1]));
    erg l = Array[Option[Array[Int, 3]], 3](); println(int: array(o: abs l[0]));
    erg m = Array[Option[abs Buffer], 3](); println(int: view(o: abs m[1]));",
        "-1 -2 -3 -4 -5 -6 -7 -8 -9 -10 -11 -12 -13",
    );
}

/// The rule holds at any depth: in a nested array, in a field of a struct
/// element and in the payload of the first variant of an enum element.
///
/// BUG-0277, REQ-TYPE-0033
#[test]
fn an_option_deep_inside_a_zeroed_element_is_none() {
    assert_main_prints(
        "nested",
        "    erg a = Array[Array[Option[Int], 2], 3](); println(int: number(o: abs a[2][1]));
    erg b = Array[Cell, 3]();
    println(int: number(o: abs b[1].held));
    println(int: buffer(o: abs b[1].text));
    erg c = Array[Signal, 3](); println(int: signal(s: abs c[1]));
    erg d = Array[Array[Cell, 2], 2](); println(int: buffer(o: abs d[1][0].text));",
        "-1 -1 -5 -1 -5",
    );
}

/// An element that owns a resource is released when it is replaced and when
/// the array ends, and an element that is `None` releases nothing.
///
/// BUG-0277, REQ-TYPE-0033
#[test]
fn an_element_is_released_only_when_it_holds_a_value() {
    assert_main_prints(
        "release",
        "    erg a = Array[Option[Name], 4]();
    a[1] = Option[Name].Some(Name { text: Buffer[2], n: 1, });
    a[1] = Option[Name].Some(Name { text: Buffer[2], n: 2, });
    println(int: name(o: abs a[1]));
    a[1] = Option[Name].None;
    println(int: name(o: abs a[1]));
    a[3] = Option[Name].Some(Name { text: Buffer[2], n: 3, });
    erg b = Array[Cell, 2]();
    b[1].text = Option[Buffer].Some(Buffer[6]);
    println(int: buffer(o: abs b[1].text) + buffer(o: abs b[0].text));",
        "901 2 902 -7 1 903",
    );
}

/// A generic verb zeroes the same elements for any payload type.
///
/// BUG-0277, REQ-TYPE-0033
#[test]
fn a_generic_verb_zeroes_options_of_any_type() {
    let source = "
struct Name { erg text: Buffer, n: Int, }
struct Pair[T] { left: Int, erg right: Option[T], }
verb empty[T](abs o: Option[T]) -> Int {
    return case abs o { Option.Some(_) => 0, Option.None => 1, };
}
verb fresh[T]() -> Int {
    erg options = Array[Option[T], 3]();
    erg pairs = Array[Pair[T], 3]();
    return empty(o: abs options[1]) + empty(o: abs pairs[2].right);
}
verb main() -> Int {
    println(int: fresh[Int]() + fresh[Buffer]() + fresh[Name]() + fresh[Array[Int, 3]]());
    return 0;
}
";
    assert_prints("generic", source, "8");
}

/// Every form that makes or reads an `Option` agrees on its tags: a
/// constructor, a binding, a `case` of each mode, a guard, an `if`, a loop, an
/// assignment, a hand-over, a return, a field and a payload.
///
/// REQ-CG-0033
#[test]
fn every_form_agrees_on_the_tags() {
    let source = "
struct Held { erg o: Option[Buffer], n: Int, }
enum Wrap { Full(Option[Int]), Empty, }

verb make(erg n: Int) -> Option[Int] {
    if n == 0 { return Option[Int].None; }
    return Option[Int].Some(n);
}
verb own(erg n: Int) -> Option[Buffer] {
    return case n { 0 => Option[Buffer].None, _ => Option[Buffer].Some(Buffer[4]), };
}
verb plain(dat o: Option[Int]) -> Int {
    return case o { Option.Some(n) if n > 5 => 100, Option.Some(n) => n, Option.None => -1, };
}
verb take(dat o: Option[Buffer]) -> Int {
    return case dat o { Option.Some(b) => buffer_length(buffer: abs b), Option.None => -2, };
}
verb deep(abs o: Option[Option[Int]]) -> Int {
    return case abs o {
        Option.Some(inner) => case abs inner { Option.Some(n) => n, Option.None => -3, },
        Option.None => -4,
    };
}
verb wrapped(abs w: Wrap) -> Int {
    return case abs w {
        Wrap.Full(o) => case abs o { Option.Some(n) => n, Option.None => -5, },
        Wrap.Empty => -6,
    };
}
verb tried(erg n: Int) -> Result[Int, Int] {
    if n == 0 { return Err(7); }
    return Ok(n);
}
verb twice(erg n: Int) -> Result[Int, Int] {
    erg value = tried(n: n)?;
    return Ok(value * 2);
}
verb main() -> Int {
    println(int: plain(o: dat make(n: 9)));
    println(int: plain(o: dat make(n: 3)));
    println(int: plain(o: dat make(n: 0)));
    println(int: take(o: dat own(n: 1)));
    println(int: take(o: dat own(n: 0)));
    erg a = Option[Option[Int]].Some(Option[Int].Some(8));
    erg b = Option[Option[Int]].Some(Option[Int].None);
    erg c = Option[Option[Int]].None;
    println(int: deep(o: abs a) + deep(o: abs b) * 10 + deep(o: abs c) * 100);
    erg d = Wrap.Full(Option[Int].Some(2));
    erg e = Wrap.Full(Option[Int].None);
    println(int: wrapped(w: abs d) + wrapped(w: abs e) * 10);
    erg held = Held { o: Option[Buffer].None, n: 1, };
    held.o = own(n: 1);
    erg some = 0;
    erg round = 0;
    loop {
        if round == 4 { break; }
        erg next = make(n: round % 2);
        some += case abs next { Option.Some(n) => n, Option.None => 0, };
        round += 1;
    }
    println(int: some);
    erg out = held.o;
    println(int: take(o: dat out));
    println(int: case dat twice(n: 4) { Result.Ok(n) => n, Result.Err(code) => -code, });
    println(int: case dat twice(n: 0) { Result.Ok(n) => n, Result.Err(code) => -code, });
    return 0;
}
";
    let source = source
        .replace("case dat twice(n: 4)", "case dat first")
        .replace(
            "    println(int: case dat first",
            "    erg first = twice(n: 4);\n    println(int: case dat first",
        )
        .replace("case dat twice(n: 0)", "case dat second")
        .replace(
            "    println(int: case dat second",
            "    erg second = twice(n: 0);\n    println(int: case dat second",
        );
    assert_prints("forms", &source, "100 3 -1 4 -2 -422 -48 2 4 8 -7");
}

/// An enum of the program counts its variants in declaration order, also when
/// they have the names of the variants of `Option` and `Result`.
///
/// REQ-CG-0033
#[test]
fn a_program_enum_counts_its_own_variants_whatever_their_names() {
    let source = "
enum Answer { Some(Int), None, Err(Int), Ok, }
verb read(abs a: Answer) -> Int {
    return case abs a {
        Answer.Ok => 1,
        Answer.None => 2,
        Answer.Some(n) => n + 10,
        Answer.Err(n) => n + 20,
    };
}
enum Other { None, Some(Int), }
verb other(abs o: Other) -> Int {
    return case abs o { Other.Some(n) => n, Other.None => 3, };
}
verb main() -> Int {
    erg a = Answer.Some(5); println(int: read(a: abs a));
    erg b = Answer.None;    println(int: read(a: abs b));
    erg c = Answer.Err(6);  println(int: read(a: abs c));
    erg d = Answer.Ok;      println(int: read(a: abs d));
    erg e = Array[Answer, 2](); println(int: read(a: abs e[1]));
    erg f = Array[Other, 2]();  println(int: other(o: abs f[1]));
    erg g = Other.Some(8);  println(int: other(o: abs g));
    return 0;
}
";
    assert_prints("named", source, "15 2 26 1 10 3 8");
}

/// A program may declare a type with the name of a type of the language. It is
/// still a type of the program: its variants count in declaration order, a
/// zeroed one is its first variant, and its values are released.
///
/// BUG-0277, REQ-CG-0033, REQ-TYPE-0033
#[test]
fn a_type_of_the_program_with_a_name_of_the_language_is_its_own_type() {
    let node = "struct Node { erg id: Int, erg bytes: Buffer, }
        perform Drop for Node { verb drop(ins self: Node) { println(int: self.id + 100); } }
        verb node(erg id: Int) -> Node { return Node { id: id, bytes: Buffer[3], }; } ";
    let plain = "enum Option { Some(Node), Nope, }
        verb main() -> Int {
            erg o = Option.Some(node(id: 5));
            println(int: case abs o { Option.Some(n) => n.id, Option.Nope => 1, });
            return 0;
        }";
    let generic = "enum Option[T] { Some(T), None, Maybe, }
        enum Result[T, E] { Err(E), Ok(T), }
        verb kind(abs o: Option[Int]) -> Int {
            return case abs o {
                Option.Some(n) => n + 7, Option.None => 1, Option.Maybe => 2,
            };
        }
        verb main() -> Int {
            erg o = Option[Node].Some(node(id: 5));
            println(int: case abs o { Option.Some(n) => n.id, Option.None => 1, Option.Maybe => 2, });
            erg zeroed = Array[Option[Int], 2]();
            println(int: kind(o: abs zeroed[1]));
            erg r = Result[Int, Node].Err(node(id: 6));
            println(int: case abs r { Result.Ok(n) => n, Result.Err(n) => n.id, });
            return 0;
        }";
    let structure = "struct Option[T] { erg v: T, k: Int, }
        verb main() -> Int {
            erg o = Option[Node] { v: node(id: 5), k: 3, };
            println(int: o.v.id + o.k);
            return 0;
        }";
    assert_prints("own-plain", &format!("{node}{plain}"), "5 105");
    assert_prints("own-generic", &format!("{node}{generic}"), "5 7 6 106 105");
    assert_prints("own-struct", &format!("{node}{structure}"), "8 105");
}

/// The zeroed value needs no code of its own, so the size of the code does not
/// follow the capacity.
///
/// BUG-0277, REQ-TYPE-0033
#[test]
fn the_code_of_a_zeroed_array_does_not_grow_with_its_capacity() {
    let size = |backend: &str, capacity: &str| {
        let source = format!(
            "struct Cell {{ n: Int, held: Option[Int], }}
            verb main() -> Int {{
                erg cells = Array[Cell, {capacity}]();
                return case abs cells[1].held {{ Option.Some(_) => 1, Option.None => 0, }};
            }}"
        );
        let object = cli_objects::object_of("zeroed-size", backend, &source)
            .unwrap_or_else(|errors| panic!("{backend}: {errors}"));
        cli_objects::text_section(&object).len()
    };
    cli_objects::on_every_backend(|backend| {
        let (small, large) = (size(backend, "1000"), size(backend, "4000"));
        assert!(large <= small + 16, "{backend}: {small} bytes, then {large}");
    });
}
