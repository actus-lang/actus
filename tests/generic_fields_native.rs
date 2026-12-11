//! The fields of the values of generic types (ADR-0068): a field has the type
//! that the value gives it, also when the value is a call in a generic verb.
//! Every program runs on every back end, under valgrind when it is installed.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-TYPE-0040
/// BUG-0278
#[test]
fn a_field_of_a_generic_struct_has_the_type_of_the_value() {
    let source = "
struct Holder[T] { erg value: T, n: Int, }
struct Text[T] { erg held: Holder[T], }
verb own() -> Int {
    erg h = Holder[Buffer] { value: Buffer[4], n: 2, };
    return buffer_length(buffer: abs h.value);
}
verb inside[T](abs other: T) -> Int {
    erg h = Holder[Buffer] { value: Buffer[5], n: 2, };
    return buffer_length(buffer: abs h.value) * 10 + size(h: abs h);
}
verb size(abs h: Holder[Buffer]) -> Int { return buffer_length(buffer: abs h.value); }
verb nested[T](abs t: Text[Buffer], abs other: T) -> Int { return buffer_length(buffer: abs t.held.value); }
verb main() -> Int {
    erg t = Text[Buffer] { held: Holder[Buffer] { value: Buffer[7], n: 1, }, };
    println(int: own()); println(int: inside(other: abs t)); println(int: nested(t: abs t, other: abs 3));
    return 0;
}
";
    assert_prints("fields", source, "4 55 7");
}

/// REQ-TYPE-0040, REQ-CLEAN-0040
#[test]
fn a_field_of_a_call_with_written_type_arguments_is_read() {
    let source = "
struct Row[T] { erg value: T, n: Int, }
verb row[T](dat value: T) -> Row[T] { return Row[T] { value: value, n: 4, }; }
verb buffer() -> Buffer { return Buffer[3]; }
verb number[U](dat u: U) -> Int { return row[U](value: dat u).n; }
verb inferred[U](dat u: U) -> Int { return row(value: dat u).n + 1; }
verb taken[U](dat u: U) -> U { erg value = row[U](value: dat u).value; return value; }
verb main() -> Int {
    println(int: number(u: dat buffer())); println(int: inferred(u: dat buffer()));
    erg back = taken(u: dat buffer());
    println(int: buffer_length(buffer: abs back)); println(int: row[Int](value: 8).value);
    return 0;
}
";
    assert_prints("calls", source, "4 5 3 8");
}

/// The result of a role method, and a value placed in an arena.
///
/// REQ-TYPE-0040
#[test]
fn a_field_of_the_result_of_a_role_method_is_read() {
    let source = "
struct Node { value: Int, }
struct Cell { erg bytes: Buffer, n: Int, }
role Make { verb cell(abs self: Self) -> Cell; }
perform Make for Node { verb cell(abs self: Node) -> Cell { return Cell { bytes: Buffer[3], n: self.value + 1, }; } }
verb made[T: Make](abs t: T) -> Int { return cell(self: abs t).n; }
verb main() -> Int {
    erg arena = Arena[1024]();
    println(int: place(arena: ins arena, value: Node { value: 5, }).value);
    erg node = Node { value: 3, };
    println(int: cell(self: abs node).n + made(t: abs node));
    erg bytes = cell(self: abs node).bytes;
    println(int: buffer_length(buffer: abs bytes));
    return 0;
}
";
    assert_prints("role-methods", source, "5 8 3");
}
