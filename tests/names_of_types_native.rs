//! Programs whose verbs and constants have the names of types (ADR-0141): the place of a name
//! says which of the three it names. Each program runs on every back end that is built in, under
//! valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::{assert_prints, assert_project_prints};

/// A verb with the name of a type of the language leaves the type as it is, in an annotation, in
/// the construction of an array or an arena, and in a value whose type is inferred.
///
/// REQ-MOD-0031
#[test]
fn a_verb_with_the_name_of_a_type_of_the_language_leaves_the_type_as_it_is() {
    let program = "
verb Int() -> Bool { return true; }
verb Usize() -> Int { return 5; }
verb Buffer(erg n: Int) -> Int { return n; }
verb Result(erg n: Int) -> Int { return n * 2; }
verb Option() -> Int { return 6; }
verb chosen(erg a: Int) -> Option[u8] {
    return case a { 1 => Option[u8].Some(5), _ => Option[u8].None, };
}
verb main() -> Int {
    erg total = 0;
    for erg i: Int in 0..3 { total = total + i; }
    for erg i: Usize in 0..3 { total = total + i as Int; }
    println(int: if Int() { total + Usize() } else { 0 });
    erg cells = Array[Int, 2](); cells[1] = 4;
    println(int: cells[1] + Buffer(n: 7));
    erg arena = Arena[64]();
    println(int: Result(n: 7));
    erg o = chosen(a: 1);
    println(int: case o { Option.Some(v) => v as Int, _ => 1, } + Option());
    return 0;
}
";
    assert_prints("verbs-of-language-types", program, "11 11 14 11");
}

/// A capacity is a constant, also where a type has its name, and the type keeps its own places.
///
/// REQ-MOD-0031
#[test]
fn a_constant_with_the_name_of_a_type_is_the_capacity_and_the_value() {
    let program = "
struct Cell[T] { v: T, }
enum Mode { A, B(Int), }
const Cell: Usize = 3;
const Mode: Int = 4;
const Option: Int = 30;
verb last(abs cells: Array[Cell[Int], Cell]) -> Int { return cells[2].v; }
verb main() -> Int {
    erg cells = Array[Cell[Int], Cell]();
    cells[2] = Cell[Int] { v: 5, };
    println(int: last(cells: abs cells) + Cell as Int);
    erg mode = Mode.B(3);
    println(int: Mode + case abs mode { Mode.A => 1, Mode.B(n) => n, });
    erg some = Option[Int].Some(4);
    println(int: Option + case dat some { Option.Some(v) => v, Option.None => 0, });
    return 0;
}
";
    assert_prints("constants-of-types", program, "8 7 34");
}

/// A call names a verb, with written type arguments or without them, and an instance of a verb
/// with the name of a type is an instance of the verb.
///
/// REQ-MOD-0031
#[test]
fn a_generic_verb_with_the_name_of_a_type_is_called_by_it() {
    let program = "
struct Cell[T] { v: T, }
verb Cell[T](dat v: T) -> Cell[T] { return Cell[T] { v: v, }; }
verb Wrap[T](dat v: T) -> T { return v; }
verb both[T](dat v: T) -> T { return Wrap[T](v: dat Wrap(v: dat v)); }
verb main() -> Int {
    erg c = Cell[Int](v: dat 5);
    erg d = Cell(v: dat 6u8);
    println(int: c.v + d.v as Int);
    println(int: Wrap[Int](v: 5) + Wrap(v: 6) + both(v: 7));
    return 0;
}
";
    assert_prints("generic-verbs-of-types", program, "11 18");
}

/// A role and a type with a `Drop` contract keep their meaning beside a verb of their name.
///
/// REQ-MOD-0031
#[test]
fn a_role_and_a_released_type_are_found_beside_a_verb_of_their_name() {
    let program = "
role Tell { verb tell(abs self: Self) -> Int; }
verb Tell() -> Int { return 2; }
struct Cell { n: Int, }
verb Cell() -> Int { return 3; }
perform Tell for Cell { verb tell(abs self: Cell) -> Int { return self.n; } }
perform Drop for Cell { verb drop(ins self: Cell) { println(int: self.n); } }
verb told[T: Tell](abs t: T) -> Int { return tell(self: abs t); }
verb main() -> Int {
    erg c = Cell { n: 9, };
    println(int: told(t: abs c) * 100 + Tell() * 10 + Cell());
    erg o = Option[Cell].Some(c);
    println(int: case abs o { Option.Some(held) => held.n + 1, Option.None => 0, });
    return 0;
}
";
    assert_prints("roles-of-verbs", program, "923 10 9");
}

/// The verb and the constant of an opened module leave the types of the module that opens it.
///
/// REQ-MOD-0031
#[test]
fn an_opened_verb_leaves_the_types_of_the_module_that_opens_it() {
    let names = "
\"\"\"Return the answer of a verb with the name of a type.\"\"\"
open verb Int() -> Bool { return true; }
\"\"\"A constant with the name of a type.\"\"\"
open const Usize: Int = 2;
";
    let program = "
import { open names, };
struct Cell { n: Int, }
verb main() -> Int {
    erg total: Int = 0;
    for erg i: Int in 0..3 { total = total + i; }
    erg cells = Array[Cell, 2]();
    for erg i: Usize in 0..2 { cells[i as Int] = Cell { n: 2, }; }
    println(int: if Int() { total + cells[1].n + Usize } else { 0 });
    return 0;
}
";
    assert_project_prints(
        "opened-names",
        &[("src/main.act", program), ("src/names.act", names)],
        "7",
    );
}

/// A method with the name of an action of the language is the method where its receiver is named,
/// and the action beside it stays the action.
///
/// REQ-MOD-0031
#[test]
fn a_method_with_the_name_of_an_action_is_built_as_the_method() {
    let program = "
struct Log { n: Int, }
role Tell {
    verb append(abs self: Self) -> String;
    verb buffer_length(abs self: Self) -> Buffer;
    verb size_of(abs self: Self) -> Bool;
}
perform Tell for Log {
    verb append(abs self: Log) -> String { return \"kept\"; }
    verb buffer_length(abs self: Log) -> Buffer { return Buffer[self.n]; }
    verb size_of(abs self: Log) -> Bool { return self.n == 3; }
}
verb main() -> Int {
    erg log = Log { n: 3, };
    erg said = append(self: abs log);
    println(string: abs said);
    erg held = buffer_length(self: abs log);
    append(handle: ins held, byte: 7);
    println(int: buffer_length(buffer: abs held));
    if size_of(self: abs log) { println(int: size_of[u32]()); }
    return 0;
}
";
    assert_prints("methods-named-like-actions", program, "kept 4 4");
}

/// A capacity written with a zero before it counts the same, so its box is an argument and a
/// receiver where the other spelling is declared.
///
/// REQ-TYPE-0081
#[test]
fn a_box_is_one_type_however_its_capacity_is_written() {
    let program = "
struct Box[N: Usize] { n: Int, b: Buffer, }
role Tell { verb tell(abs self: Self) -> Int; verb end(dat self: Self) -> Int; }
perform Tell for Box[16] {
    verb tell(abs self: Box[16]) -> Int { return self.n; }
    verb end(dat self: Box[16]) -> Int { return self.n * 2; }
}
verb look(abs b: Box[16]) -> Int { return b.n + buffer_length(buffer: abs b.b); }
verb any[N: Usize](abs b: Box[N]) -> Int { return N as Int; }
verb main() -> Int {
    erg b = Box[016] { n: 3, b: Buffer[4], };
    println(int: look(b: abs b) + tell(self: abs b) * 10 + any(b: abs b) * 100);
    println(int: end(self: dat b));
    return 0;
}
";
    assert_prints("capacity-spellings", program, "1637 6");
}
