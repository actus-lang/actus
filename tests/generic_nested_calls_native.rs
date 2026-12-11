//! A generic verb that calls another generic verb with a type of its own
//! parameters (ADR-0068): the call is specialized with the types that the
//! caller was given, whatever the two verbs call their parameters.
#![cfg(unix)]

#[path = "codegen/checked_runs.rs"]
mod checked_runs;
#[path = "codegen/cli_objects.rs"]
mod cli_objects;

use checked_runs::assert_prints;

/// REQ-CG-0035
#[test]
fn the_parameters_of_the_two_verbs_may_have_different_names() {
    let source = "
struct Store[T] { value: T, n: Int, }
verb size[T](abs value: T) -> Int { return 1; }
verb zeroed[T]() -> Int { erg places = Array[T, 4](); return 4; }
verb free[U]() -> Int { return zeroed[Option[U]](); }
verb twice[V]() -> Int { return free[V]() + free[Store[V]](); }
verb both[A, B](abs left: A, abs right: B) -> Int {
    return size[A](value: abs left) + size(value: abs right) * 10;
}
verb main() -> Int {
    println(int: free[Int]());
    println(int: twice[Buffer]());
    erg left = Buffer[1];
    erg right = Store[Int] { value: 1, n: 2, };
    println(int: both(left: abs left, right: abs right));
    return 0;
}
";
    assert_prints("names", source, "4 8 11");
}

/// REQ-CG-0035
#[test]
fn a_constant_parameter_is_handed_on() {
    let source = "
struct Store[N: Usize] { cells: Array[Int, N], n: Int, }
verb length[N: Usize](abs cells: Array[Int, N]) -> Int { erg n = 0; for erg i in cells { n += 1; } return n; }
verb make[M: Usize]() -> Result[Array[Int, M], Int] { return Ok(Array[Int, M]()); }
verb measure[K: Usize]() -> Int {
    erg made = make[K]();
    return case dat made { Result.Ok(cells) => length(cells: abs cells), Result.Err(n) => n, };
}
verb main() -> Int { println(int: measure[3]() * 10 + measure[5]()); return 0; }
";
    assert_prints("constants", source, "35");
}

/// A type of the program may have the name of a type parameter.
///
/// REQ-CG-0035
#[test]
fn a_type_with_the_name_of_a_parameter_is_a_type() {
    let source = "
struct T { n: Int, }
verb count[T](abs value: T) -> Int { return 1; }
verb outer[U](abs value: U) -> Int { return count[U](value: abs value) * 10; }
verb main() -> Int {
    erg t = T { n: 1, };
    println(int: count[T](value: abs t) + outer[T](value: abs t) + count(value: abs t));
    return 0;
}
";
    assert_prints("spelling", source, "12");
}
